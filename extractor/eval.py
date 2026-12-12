"""Evaluate Lyric Extractor accuracy against LRCLIB Synced Lyrics.

Usage: uv run --project extractor python extractor/eval.py <song.lrc> [...]
"""
from __future__ import annotations

import argparse
import contextlib
import io
import json
import re
import statistics
import subprocess
import sys
import tempfile
import urllib.parse
import urllib.request
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from pathlib import Path

from extractor.lyrics import clean_lines, detect_language

WITHIN_SECONDS = 0.5
_TIME_TAG = re.compile(r"\[(\d+):(\d+(?:\.\d+)?)\]")
_WORD_TAG = re.compile(r"<(\d+):(\d+(?:\.\d+)?)>")
_OFFSET_TAG = re.compile(r"^\[offset:\s*([+-]?\d+)\s*\]$", re.IGNORECASE)

DurationLookup = Callable[[str, str, int, float], int]
ExtractorRunner = Callable[[str, str, int, Path, Path], None]


@dataclass(frozen=True)
class Metrics:
    lines: int
    raw_errors: tuple[float, ...]
    shifted_errors: tuple[float, ...]
    best_offset: float
    median_abs: float
    within_half: float
    shifted_median_abs: float
    shifted_within_half: float

    def within(self, threshold: float, *, shifted: bool = True) -> float:
        errors = self.shifted_errors if shifted else self.raw_errors
        return sum(abs(e) <= threshold + 1e-9 for e in errors) / len(errors)


@dataclass(frozen=True)
class SongResult:
    name: str
    language: str
    metrics: Metrics
    word_metrics: Metrics | None = None
    word_total: int = 0
    end_metrics: Metrics | None = None


def _parse_word_tags(body: str, offset_s: float) -> tuple[str, tuple[tuple[float, str], ...], float | None]:
    """Strip enhanced-LRC `<mm:ss.xx>` tags from `body`, returning `(plain, words, trailing_end)`."""
    matches = list(_WORD_TAG.finditer(body))
    if not matches:
        return body, (), None
    words: list[tuple[float, str]] = []
    plain_parts: list[str] = []
    end_t: float | None = None
    if matches[0].start() > 0:
        plain_parts.append(body[: matches[0].start()])
    for i, m in enumerate(matches):
        t = int(m.group(1)) * 60 + float(m.group(2)) - offset_s
        end = matches[i + 1].start() if i + 1 < len(matches) else len(body)
        piece = body[m.end() : end]
        plain_parts.append(piece)
        if piece:
            words.append((t, piece))
        elif i == len(matches) - 1:
            end_t = t
    return "".join(plain_parts), tuple(words), end_t


def _parse_lrc_entries(text: str) -> list[tuple[float, float | None, str, tuple[tuple[float, str], ...]]]:
    """Timed sung lines `(start_seconds, end_seconds, text, words)` in time order, matching `clean_lines` filtering."""
    offset_s = 0.0
    entries: list[tuple[float, float | None, str, tuple[tuple[float, str], ...]]] = []
    for raw in text.replace("\ufeff", "").splitlines():
        line = raw.strip()
        if offset_match := _OFFSET_TAG.match(line):
            offset_s = int(offset_match.group(1)) / 1000.0
            continue
        times: list[float] = []
        pos = 0
        while match := _TIME_TAG.match(line, pos):
            times.append(int(match.group(1)) * 60 + float(match.group(2)))
            pos = match.end()
        if not times:
            continue
        plain, words, end_t = _parse_word_tags(line[pos:], offset_s)
        cleaned = clean_lines(plain)
        if not cleaned:
            continue
        for t in times:
            entries.append((t, end_t, cleaned[0], words))
    entries.sort(key=lambda item: item[0])
    return [(t - offset_s, end_t, body, words) for t, end_t, body, words in entries]


def parse_word_lrc(text: str) -> list[tuple[float, str, tuple[tuple[float, str], ...]]]:
    """Timed sung lines `(start_seconds, text, words)` in time order, matching `clean_lines` filtering."""
    return [(t, body, words) for t, _, body, words in _parse_lrc_entries(text)]


def parse_lrc(text: str) -> list[tuple[float, str]]:
    """Timed sung lines `(start_seconds, text)` in time order, matching `clean_lines` filtering."""
    return [(t, body) for t, body, _ in parse_word_lrc(text)]


def _summarise(errors: Sequence[float]) -> tuple[float, float]:
    abs_err = [abs(e) for e in errors]
    within = sum(e <= WITHIN_SECONDS + 1e-9 for e in abs_err) / len(abs_err)
    return statistics.median(abs_err), within


def score_times(ground_truth: Sequence[float], predicted: Sequence[float]) -> Metrics:
    """Raw and constant-offset-removed error metrics for paired line start times."""
    if not ground_truth or len(ground_truth) != len(predicted):
        raise ValueError(f"Line count mismatch: ground truth has {len(ground_truth)}, extractor has {len(predicted)}")
    raw = tuple(p - g for g, p in zip(ground_truth, predicted))
    offset = statistics.median(raw)
    shifted = tuple(e - offset for e in raw)
    med, within = _summarise(raw)
    s_med, s_within = _summarise(shifted)
    return Metrics(len(raw), raw, shifted, offset, med, within, s_med, s_within)


def _word_positions(words: Sequence[tuple[float, str]]) -> dict[int, float]:
    """Map each word's first visible character index in the stripped line to its start time."""
    full = "".join(text for _, text in words)
    trim_lead = len(full) - len(full.lstrip())
    pos = 0
    out: dict[int, float] = {}
    for t, text in words:
        lead = len(text) - len(text.lstrip())
        visible = text.strip()
        if any(c.isalnum() for c in visible):
            out[pos + lead - trim_lead] = t
        pos += len(text)
    return out


def score_words(
    ref_lines: Sequence[Sequence[tuple[float, str]]],
    pred_lines: Sequence[Sequence[tuple[float, str]]],
) -> tuple[Metrics | None, int]:
    """Score word start times matched by line and character position. Returns `(metrics, total_ref_words)`."""
    if len(ref_lines) != len(pred_lines):
        raise ValueError(f"Line count mismatch: ground truth has {len(ref_lines)}, extractor has {len(pred_lines)}")
    gt_times: list[float] = []
    pred_times: list[float] = []
    total_ref = 0
    for ref_words, pred_words in zip(ref_lines, pred_lines):
        if not ref_words:
            continue
        ref_pos = _word_positions(ref_words)
        total_ref += len(ref_pos)
        if not pred_words:
            continue
        pred_pos = _word_positions(pred_words)
        for char_idx, gt_t in ref_pos.items():
            if char_idx in pred_pos:
                gt_times.append(gt_t)
                pred_times.append(pred_pos[char_idx])
    if not gt_times:
        return None, total_ref
    return score_times(gt_times, pred_times), total_ref


def score_ends(
    ref_ends: Sequence[float | None],
    pred_ends: Sequence[float | None],
    *,
    offset: float | None = None,
) -> Metrics | None:
    """Score trailing `<end>` tags on lines present in both ref and pred, shifted by the song's word offset."""
    if len(ref_ends) != len(pred_ends):
        raise ValueError(f"Line count mismatch: ground truth has {len(ref_ends)}, extractor has {len(pred_ends)}")
    pairs = [(g, p) for g, p in zip(ref_ends, pred_ends) if g is not None and p is not None]
    if not pairs:
        return None
    raw = tuple(p - g for g, p in pairs)
    # Use the song's word-start offset so systematic early/late line-end bias is preserved rather than cancelled out.
    shift = offset if offset is not None else statistics.median(raw)
    shifted = tuple(e - shift for e in raw)
    med, within = _summarise(raw)
    s_med, s_within = _summarise(shifted)
    return Metrics(len(raw), raw, shifted, statistics.median(raw), med, within, s_med, s_within)


def aggregate_errors(items: Sequence[Metrics]) -> Metrics:
    """Pool raw errors and per-song offset-removed errors across songs."""
    raw = tuple(e for m in items for e in m.raw_errors)
    shifted = tuple(e for m in items for e in m.shifted_errors)
    if not raw:
        raise ValueError("No songs to aggregate")
    med, within = _summarise(raw)
    s_med, s_within = _summarise(shifted)
    return Metrics(len(raw), raw, shifted, statistics.median(raw), med, within, s_med, s_within)


def _lrclib_search(params: dict[str, str]) -> list[dict]:
    req = urllib.request.Request(
        f"https://lrclib.net/api/search?{urllib.parse.urlencode(params)}",
        headers={"User-Agent": "FloatLyric/eval"},
    )
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read().decode("utf-8"))


def _pick_duration(hits: Sequence[dict], expected_lines: int, min_duration: float, *, require_exact: bool = False) -> int | None:
    valid = [h for h in hits if isinstance(h.get("duration"), (int, float)) and h["duration"] >= min_duration]
    for hit in valid:
        synced = hit.get("syncedLyrics")
        if isinstance(synced, str) and len(parse_lrc(synced)) == expected_lines:
            return int(hit["duration"])
    if not require_exact and valid:
        return int(valid[0]["duration"])
    return None


def lrclib_duration(artist: str, title: str, expected_lines: int, min_duration: float = 0.0) -> int:
    """Look up the track's whole-second duration on LRCLIB, ignoring entries shorter than the last lyric line."""
    duration = _pick_duration(_lrclib_search({"artist_name": artist, "track_name": title}), expected_lines, min_duration)
    if duration is not None:
        return duration
    # Artist spelling can differ between Spotify and LRCLIB (e.g. Yuika vs 『ユイカ』); require exact line count.
    duration = _pick_duration(_lrclib_search({"track_name": title}), expected_lines, min_duration, require_exact=True)
    if duration is not None:
        return duration
    raise RuntimeError(f"No LRCLIB duration for {artist} - {title}")


def run_extractor_cli(artist: str, title: str, duration: int, plain: Path, out: Path) -> None:
    cmd = [sys.executable, "-m", "extractor", "--artist", artist, "--title", title,
           "--duration", str(duration), str(plain), "-o", str(out)]
    proc = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8")
    if proc.returncode != 0:
        raise RuntimeError(proc.stderr.strip() or f"extractor exited with {proc.returncode}")


def cached_vocals(song_stem: str, *, data_root: Path | None = None) -> Path:
    """Locate cached vocals_bs.wav (preferred) or vocals.wav for '<Artist> - <Title>' from searches.json."""
    from extractor.youtube_source import _read_searches, data_dir

    root = data_dir(data_root)
    prefix = f"{song_stem} ("
    for key, video_id in _read_searches(root / "searches.json").items():
        if key.startswith(prefix):
            vdir = root / "media" / "youtube" / video_id
            for name in ("vocals_bs.wav", "vocals.wav"):
                vocals = vdir / name
                if vocals.is_file() and vocals.stat().st_size:
                    return vocals
    raise FileNotFoundError(f"No cached vocals_bs.wav or vocals.wav for {song_stem}")


def evaluate_cached(
    lrc_path: Path,
    model,
    *,
    ctc_bundles: dict | None = None,
    device: str = "cuda",
    data_root: Path | None = None,
) -> SongResult:
    """Evaluate a ground-truth .lrc directly against cached vocals, reusing loaded models."""
    from extractor.align import align_lines
    from extractor.ctc import CTC_MODELS, load_ctc

    gt = _parse_lrc_entries(lrc_path.read_text(encoding="utf-8"))
    if not gt:
        raise ValueError(f"No timed lines in {lrc_path.name}")
    gt_times = [t for t, _, _, _ in gt]
    gt_ends = [end for _, end, _, _ in gt]
    gt_lines = [line for _, _, line, _ in gt]
    gt_words = [words for _, _, _, words in gt]
    lang = detect_language(gt_lines)
    bundle = None
    if ctc_bundles is not None and lang in CTC_MODELS:
        if lang not in ctc_bundles:
            ctc_bundles[lang] = load_ctc(lang, device=device)
        bundle = ctc_bundles[lang]
    with contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()):
        timed = align_lines(
            cached_vocals(lrc_path.stem, data_root=data_root),
            gt_lines,
            lang,
            device=device,
            model=model,
            ctc_bundle=bundle,
        )
    word_metrics, word_total = score_words(gt_words, [line.words for line in timed]) if any(gt_words) else (None, 0)
    pred_ends = [max(line.words[-1][0], line.end) if line.words else None for line in timed]
    end_metrics = (
        score_ends(gt_ends, pred_ends, offset=word_metrics.best_offset)
        if word_metrics is not None and any(e is not None for e in gt_ends)
        else None
    )
    return SongResult(
        lrc_path.stem,
        lang,
        score_times(gt_times, [line.start for line in timed]),
        word_metrics,
        word_total,
        end_metrics,
    )


def evaluate_file(
    lrc_path: Path,
    *,
    lookup_duration: DurationLookup = lrclib_duration,
    run_extractor: ExtractorRunner = run_extractor_cli,
) -> SongResult:
    if " - " not in lrc_path.stem:
        raise ValueError(f"Expected '<Artist> - <Title>.lrc': {lrc_path.name}")
    artist, title = lrc_path.stem.split(" - ", 1)
    gt = _parse_lrc_entries(lrc_path.read_text(encoding="utf-8"))
    if not gt:
        raise ValueError(f"No timed lines in {lrc_path.name}")
    gt_times = [t for t, _, _, _ in gt]
    gt_ends = [end for _, end, _, _ in gt]
    gt_lines = [line for _, _, line, _ in gt]
    gt_words = [words for _, _, _, words in gt]
    duration = lookup_duration(artist, title, len(gt_lines), gt_times[-1])
    with tempfile.TemporaryDirectory(prefix="floatlyric-eval-") as tmp:
        plain = Path(tmp) / "plain.txt"
        out = Path(tmp) / "out.lrc"
        plain.write_text("\n".join(gt_lines) + "\n", encoding="utf-8")
        run_extractor(artist, title, duration, plain, out)
        pred = _parse_lrc_entries(out.read_text(encoding="utf-8"))
    metrics = score_times(gt_times, [t for t, _, _, _ in pred])
    word_metrics, word_total = score_words(gt_words, [w for _, _, _, w in pred]) if any(gt_words) else (None, 0)
    end_metrics = (
        score_ends(gt_ends, [e for _, e, _, _ in pred], offset=word_metrics.best_offset)
        if word_metrics is not None and any(e is not None for e in gt_ends)
        else None
    )
    return SongResult(lrc_path.stem, detect_language(gt_lines), metrics, word_metrics, word_total, end_metrics)


def _row(
    label: str,
    lang: str,
    m: Metrics,
    *,
    show_offset: bool = True,
    show_words: bool = False,
    wm: Metrics | None = None,
    word_total: int = 0,
    em: Metrics | None = None,
) -> str:
    offset = f"{m.best_offset:+.2f}s" if show_offset else "—"
    base = (
        f"| {label} | {lang} | {m.lines} | {m.median_abs:.2f}s | {m.within_half:.0%} "
        f"| {offset} | {m.shifted_median_abs:.2f}s | {m.shifted_within_half:.0%} |"
    )
    if not show_words:
        return base
    if wm is not None:
        cov = f"{wm.lines}/{word_total} ({wm.lines / word_total:.0%})" if word_total else f"{wm.lines}/0"
        w_off = f"{wm.best_offset:+.2f}s" if show_offset else "—"
        end_col = f"{em.shifted_within_half:.0%}" if em is not None else "—"
        return (
            f"{base} {cov} | {w_off} | {wm.shifted_median_abs:.2f}s | {wm.within(0.2):.0%} "
            f"| {wm.within(0.3):.0%} | {wm.shifted_within_half:.0%} | {end_col} |"
        )
    count = f"0/{word_total} (0%)" if word_total else "—"
    return f"{base} {count} | — | — | — | — | — | — |"


def format_report(results: Sequence[SongResult]) -> str:
    has_words = any(r.word_total > 0 or r.word_metrics is not None for r in results)
    if has_words:
        header = [
            "| Song | Lang | Lines | Median | ≤0.5s | Offset | Shifted median | Shifted ≤0.5s | Words | Word offset | Word shifted med | Word shifted ≤0.2s | Word shifted ≤0.3s | Word shifted ≤0.5s | End shifted ≤0.5s |",
            "| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
        ]
    else:
        header = [
            "| Song | Lang | Lines | Median | ≤0.5s | Offset | Shifted median | Shifted ≤0.5s |",
            "| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |",
        ]
    rows = [
        _row(
            r.name,
            r.language,
            r.metrics,
            show_words=has_words,
            wm=r.word_metrics,
            word_total=r.word_total,
            em=r.end_metrics,
        )
        for r in results
    ]
    by_lang = []
    for lang in ("en", "zh", "ja"):
        group = [r for r in results if r.language == lang]
        if group:
            w_group = [r.word_metrics for r in group if r.word_metrics is not None]
            e_group = [r.end_metrics for r in group if r.end_metrics is not None]
            w_tot = sum(r.word_total for r in group)
            by_lang.append(
                _row(
                    f"**{lang} subtotal**",
                    lang,
                    aggregate_errors([r.metrics for r in group]),
                    show_offset=False,
                    show_words=has_words,
                    wm=aggregate_errors(w_group) if w_group else None,
                    word_total=w_tot,
                    em=aggregate_errors(e_group) if e_group else None,
                )
            )
    all_wm = [r.word_metrics for r in results if r.word_metrics is not None]
    all_em = [r.end_metrics for r in results if r.end_metrics is not None]
    all_wtot = sum(r.word_total for r in results)
    overall = _row(
        "**Overall**",
        "all",
        aggregate_errors([r.metrics for r in results]),
        show_offset=False,
        show_words=has_words,
        wm=aggregate_errors(all_wm) if all_wm else None,
        word_total=all_wtot,
        em=aggregate_errors(all_em) if all_em else None,
    )
    return "\n".join([*header, *rows, *by_lang, overall])


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Evaluate Lyric Extractor against LRCLIB Synced Lyrics.")
    parser.add_argument("--cached", action="store_true",
                        help="reuse cached vocals.wav from searches.json and load Whisper once in-process (no LRCLIB)")
    parser.add_argument("files", nargs="+", type=Path, help="Ground-truth .lrc files ('<Artist> - <Title>.lrc')")
    args = parser.parse_args(argv)
    sys.stdout.reconfigure(encoding="utf-8")  # the report has ≤; a cp950 console cannot print it
    model = None
    device = "cuda"
    ctc_bundles: dict = {}
    if args.cached:
        import stable_whisper
        from extractor.align import WHISPER_MODEL, resolve_device

        device = resolve_device("auto")
        model = stable_whisper.load_faster_whisper(WHISPER_MODEL, device=device,
                                                   compute_type="float16" if device == "cuda" else "float32")
    results: list[SongResult] = []
    failures: list[str] = []
    for path in args.files:
        print(f"Evaluating {path.name}...", file=sys.stderr, flush=True)
        try:
            results.append(
                evaluate_cached(path, model, ctc_bundles=ctc_bundles, device=device)
                if args.cached
                else evaluate_file(path)
            )
        except Exception as error:
            failures.append(f"{path.name}: {error}")
            print(f"  FAILED: {error}", file=sys.stderr, flush=True)
    if results:
        print(format_report(results))
    if failures:
        print("\nFailures:\n" + "\n".join(f"- {f}" for f in failures), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
