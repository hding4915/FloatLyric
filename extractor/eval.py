"""Evaluate Lyric Extractor accuracy against LRCLIB Synced Lyrics.

Usage: uv run --project extractor python extractor/eval.py [--audio-dir DIR] [--out-dir DIR] <song.lrc> [...]

--audio-dir aligns to local '<Artist> - <Title>.<ext>' audio instead of YouTube (and skips LRCLIB);
--out-dir keeps each song's predicted .lrc for rescoring later.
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
import time
import urllib.parse
import urllib.request
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from pathlib import Path

from extractor.lyrics import clean_lines, detect_language

WITHIN_SECONDS = 0.5
AUDIO_EXTENSIONS = (".flac", ".wav", ".m4a", ".opus", ".webm", ".ogg", ".mp3", ".aac")
_TIME_TAG = re.compile(r"\[(\d+):(\d+(?:\.\d+)?)\]")
_OFFSET_TAG = re.compile(r"^\[offset:\s*([+-]?\d+)\s*\]$", re.IGNORECASE)

DurationLookup = Callable[[str, str, int, float], int]
ExtractorRunner = Callable[..., None]  # (artist, title, duration | None, plain, out, *, audio=None)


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


@dataclass(frozen=True)
class SongResult:
    name: str
    language: str
    metrics: Metrics


def parse_lrc(text: str) -> list[tuple[float, str]]:
    """Timed sung lines `(start_seconds, text)` in time order, matching `clean_lines` filtering."""
    offset_s = 0.0
    entries: list[tuple[float, str]] = []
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
        cleaned = clean_lines(line[pos:])
        if not cleaned:
            continue
        for t in times:
            entries.append((t, cleaned[0]))
    entries.sort(key=lambda item: item[0])
    return [(t - offset_s, body) for t, body in entries]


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


def run_extractor_cli(artist: str, title: str, duration: int | None, plain: Path, out: Path, *, audio: Path | None = None) -> None:
    cmd = [sys.executable, "-m", "extractor", "--artist", artist, "--title", title]
    if duration is not None:
        cmd += ["--duration", str(duration)]
    if audio is not None:
        cmd += ["--audio", str(audio)]
    cmd += [str(plain), "-o", str(out)]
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


def find_audio(audio_dir: Path, song_stem: str) -> Path:
    """The '<Artist> - <Title>.<ext>' audio file for a ground-truth .lrc stem."""
    for ext in AUDIO_EXTENSIONS:
        candidate = audio_dir / f"{song_stem}{ext}"
        if candidate.is_file() and candidate.stat().st_size:
            return candidate
    raise FileNotFoundError(f"No audio for {song_stem} in {audio_dir} ({', '.join(AUDIO_EXTENSIONS)})")


def _save_prediction(out_dir: Path | None, song_stem: str, lrc_text: str) -> None:
    if out_dir is not None:
        out_dir.mkdir(parents=True, exist_ok=True)
        (out_dir / f"{song_stem}.lrc").write_text(lrc_text, encoding="utf-8")


def evaluate_cached(
    lrc_path: Path,
    model,
    *,
    ctc_bundles: dict | None = None,
    device: str = "cuda",
    data_root: Path | None = None,
    audio: Path | None = None,
    out_dir: Path | None = None,
) -> SongResult:
    """Evaluate a ground-truth .lrc directly against cached vocals (or `audio`'s, separated once), reusing loaded models."""
    from extractor.align import align_lines, separate_vocals, stem_duration
    from extractor.ctc import CTC_MODELS, load_ctc
    from extractor.lyrics import format_lrc

    gt = parse_lrc(lrc_path.read_text(encoding="utf-8"))
    if not gt:
        raise ValueError(f"No timed lines in {lrc_path.name}")
    gt_times = [t for t, _ in gt]
    gt_lines = [line for _, line in gt]
    lang = detect_language(gt_lines)
    bundle = None
    if ctc_bundles is not None and lang in CTC_MODELS:
        if lang not in ctc_bundles:
            ctc_bundles[lang] = load_ctc(lang, device=device)
        bundle = ctc_bundles[lang]
    with contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()):
        if audio is not None:
            from extractor.local_source import local_audio

            vocals = separate_vocals(local_audio(audio, data_root=data_root).audio_path, device=device)
        else:
            vocals = cached_vocals(lrc_path.stem, data_root=data_root)
        timed = align_lines(
            vocals,
            gt_lines,
            lang,
            device=device,
            model=model,
            ctc_bundle=bundle,
        )
    if out_dir is not None:
        _save_prediction(out_dir, lrc_path.stem, format_lrc(timed, track_end=stem_duration(vocals)))
    return SongResult(lrc_path.stem, lang, score_times(gt_times, [s for s, _, _ in timed]))


def evaluate_file(
    lrc_path: Path,
    *,
    lookup_duration: DurationLookup = lrclib_duration,
    run_extractor: ExtractorRunner = run_extractor_cli,
    audio: Path | None = None,
    out_dir: Path | None = None,
) -> SongResult:
    if " - " not in lrc_path.stem:
        raise ValueError(f"Expected '<Artist> - <Title>.lrc': {lrc_path.name}")
    artist, title = lrc_path.stem.split(" - ", 1)
    gt = parse_lrc(lrc_path.read_text(encoding="utf-8"))
    if not gt:
        raise ValueError(f"No timed lines in {lrc_path.name}")
    gt_times = [t for t, _ in gt]
    gt_lines = [line for _, line in gt]
    with tempfile.TemporaryDirectory(prefix="floatlyric-eval-") as tmp:
        plain = Path(tmp) / "plain.txt"
        out = Path(tmp) / "out.lrc"
        plain.write_text("\n".join(gt_lines) + "\n", encoding="utf-8")
        if audio is not None:  # the extractor reads the track's length from the audio itself
            run_extractor(artist, title, None, plain, out, audio=audio)
        else:
            run_extractor(artist, title, lookup_duration(artist, title, len(gt_lines), gt_times[-1]), plain, out)
        pred_text = out.read_text(encoding="utf-8")
        pred = parse_lrc(pred_text)
    _save_prediction(out_dir, lrc_path.stem, pred_text)
    metrics = score_times(gt_times, [t for t, _ in pred])
    return SongResult(lrc_path.stem, detect_language(gt_lines), metrics)


def _row(label: str, lang: str, m: Metrics, *, show_offset: bool = True) -> str:
    offset = f"{m.best_offset:+.2f}s" if show_offset else "—"
    return (
        f"| {label} | {lang} | {m.lines} | {m.median_abs:.2f}s | {m.within_half:.0%} "
        f"| {offset} | {m.shifted_median_abs:.2f}s | {m.shifted_within_half:.0%} |"
    )


def format_report(results: Sequence[SongResult]) -> str:
    header = [
        "| Song | Lang | Lines | Median | ≤0.5s | Offset | Shifted median | Shifted ≤0.5s |",
        "| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    rows = [_row(r.name, r.language, r.metrics) for r in results]
    by_lang = []
    for lang in ("en", "zh", "ja"):
        group = [r.metrics for r in results if r.language == lang]
        if group:
            by_lang.append(_row(f"**{lang} subtotal**", lang, aggregate_errors(group), show_offset=False))
    overall = _row("**Overall**", "all", aggregate_errors([r.metrics for r in results]), show_offset=False)
    return "\n".join([*header, *rows, *by_lang, overall])


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Evaluate Lyric Extractor against LRCLIB Synced Lyrics.")
    parser.add_argument("--cached", action="store_true",
                        help="reuse cached vocals.wav from searches.json and load Whisper once in-process (no LRCLIB)")
    parser.add_argument("--audio-dir", type=Path,
                        help="align to '<Artist> - <Title>.<ext>' audio from this folder instead of YouTube (no LRCLIB)")
    parser.add_argument("--out-dir", type=Path, help="save each song's predicted .lrc here")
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
        started = time.perf_counter()
        try:
            audio = find_audio(args.audio_dir, path.stem) if args.audio_dir is not None else None
            results.append(
                evaluate_cached(path, model, ctc_bundles=ctc_bundles, device=device, audio=audio, out_dir=args.out_dir)
                if args.cached
                else evaluate_file(path, audio=audio, out_dir=args.out_dir)
            )
            print(f"  done in {time.perf_counter() - started:.1f} s", file=sys.stderr, flush=True)
        except Exception as error:
            failures.append(f"{path.name}: {error}")
            print(f"  FAILED after {time.perf_counter() - started:.1f} s: {error}", file=sys.stderr, flush=True)
    if results:
        print(format_report(results))
    if failures:
        print("\nFailures:\n" + "\n".join(f"- {f}" for f in failures), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
