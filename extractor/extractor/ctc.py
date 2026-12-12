"""CTC forced alignment via torchaudio.functional.forced_align and Apache-2.0 Wav2Vec2/HuBERT models."""
from __future__ import annotations

import math
import re
from collections.abc import Callable
from pathlib import Path
from typing import Any

from .lyrics import TimedLine

SAMPLE_RATE = 16000
CHUNK_SECONDS = 30
OVERLAP_SECONDS = 2
CONSENSUS_MAX_GAP = 1.2
# Per-language thresholds on mean CTC token probability (zh/ja have ~3k-4k homophone classes);
# tuned on Dev NetEase word-level references (en: 0.3->0.5, ja: 0.05->0.01; zh kept at 0.005 with no Dev zh refs).
CTC_WORD_CONFIDENCE: dict[str, float] = {"en": 0.5, "zh": 0.005, "ja": 0.01}

CTC_MODELS: dict[str, str] = {
    "en": "facebook/hubert-large-ls960-ft",
    "zh": "jonatasgrosman/wav2vec2-large-xlsr-53-chinese-zh-cn",
    "ja": "jonatasgrosman/wav2vec2-large-xlsr-53-japanese",
}

CTC_MODEL_LABELS: dict[str, str] = {
    "en": "English alignment model (HuBERT-large)",
    "zh": "Chinese alignment model (Wav2Vec2)",
    "ja": "Japanese alignment model (Wav2Vec2)",
}

CTC_MODEL_SIZES_MB: dict[str, int] = {
    "en": 1260,
    "zh": 1270,
    "ja": 1270,
}


def is_ctc_cached(language: str) -> bool:
    """True when the Hugging Face CTC weights for `language` are already in the local cache."""
    model_id = CTC_MODELS.get(language)
    if model_id is None:
        return True
    from huggingface_hub import try_to_load_from_cache

    return any(isinstance(try_to_load_from_cache(model_id, fname), str) for fname in ("model.safetensors", "pytorch_model.bin"))

Timed = list[TimedLine]
_Unit = tuple[str, int, int, float]  # (text, token_start, token_end, frac_within_span)

_t2s_converter: Any = None
_ja_tagger: Any = None


def _to_simplified(text: str) -> str:
    global _t2s_converter
    if _t2s_converter is None:
        from opencc import OpenCC

        _t2s_converter = OpenCC("t2s")
    return _t2s_converter.convert(text)


def _get_ja_tagger() -> Any:
    global _ja_tagger
    if _ja_tagger is None:
        import fugashi

        _ja_tagger = fugashi.Tagger()
    return _ja_tagger


def build_zh_pinyin_map(vocab: dict[str, int]) -> dict[str, int]:
    """Map Mandarin pinyin (with and without tone) to an in-vocab Chinese token ID for zero-OOV fallback."""
    from pypinyin import Style, lazy_pinyin

    py_map: dict[str, int] = {}
    for ch, idx in vocab.items():
        if len(ch) == 1 and "\u4e00" <= ch <= "\u9fff":
            py_map.setdefault(lazy_pinyin(ch, style=Style.TONE3)[0], idx)
            py_map.setdefault(lazy_pinyin(ch, style=Style.NORMAL)[0], idx)
    return py_map


def _add_unit(
    units: list[list[Any]],
    pending: list[str],
    text: str,
    tok_start: int | None,
    tok_end: int | None = None,
    frac: float = 0.0,
) -> None:
    if tok_start is None:
        if units:
            units[-1][0] += text
        else:
            pending.append(text)
        return
    prefix = "".join(pending)
    pending.clear()
    units.append([prefix + text, tok_start, tok_start if tok_end is None else tok_end, frac])


def _is_latin_word_char(ch: str) -> bool:
    return ch.isascii() and (ch.isalnum() or ch == "'")


def _append_char_units(
    units: list[list[Any]],
    pending: list[str],
    raw: str,
    char_toks: list[int | None],
) -> None:
    """Group consecutive ASCII word chars as one word; keep every CJK/non-ASCII char as a single unit."""
    k = 0
    n = len(raw)
    while k < n:
        if _is_latin_word_char(raw[k]):
            end = k + 1
            while end < n and _is_latin_word_char(raw[end]):
                end += 1
            valid = [t for t in char_toks[k:end] if t is not None]
            _add_unit(units, pending, raw[k:end], valid[0] if valid else None, valid[-1] if valid else None)
            k = end
        else:
            _add_unit(units, pending, raw[k], char_toks[k])
            k += 1


def _encode_lines_with_units(
    lines: list[str],
    language: str,
    vocab: dict[str, int],
    *,
    zh_pinyin_map: dict[str, int] | None = None,
) -> tuple[list[int], list[tuple[int, int] | None], list[tuple[_Unit, ...]]]:
    """Convert lyric lines to CTC target token IDs, per-line spans, and per-word/char unit spans."""
    sep_id = vocab.get("|")
    tokens: list[int] = []
    line_ranges: list[tuple[int, int] | None] = []
    line_units: list[tuple[_Unit, ...]] = []

    for raw in lines:
        toks: list[int] = []
        units: list[list[Any]] = []
        pending: list[str] = []
        if language == "en":
            from anyascii import anyascii

            chunks = re.findall(r"\S+\s*", raw)
            lead = len(raw) - len(raw.lstrip())
            if lead and chunks:
                chunks[0] = raw[:lead] + chunks[0]
            had_word = False
            for chunk in chunks:
                sub_words = re.sub(r"[^A-Z' ]+", " ", anyascii(chunk).upper()).split()
                c_start: int | None = None
                c_end: int | None = None
                for w in sub_words:
                    if had_word and sep_id is not None:
                        toks.append(sep_id)
                    had_word = True
                    w_start = len(toks)
                    toks.extend(vocab[c] for c in w if c in vocab)
                    if len(toks) > w_start:
                        if c_start is None:
                            c_start = w_start
                        c_end = len(toks) - 1
                _add_unit(units, pending, chunk, c_start, c_end)
        elif language == "zh":
            from pypinyin import Style, lazy_pinyin

            simplified = _to_simplified(raw).upper()
            char_toks: list[int | None] = []
            for ch in simplified:
                if ch in vocab and ch != "|":
                    char_toks.append(len(toks))
                    toks.append(vocab[ch])
                elif "\u4e00" <= ch <= "\u9fff" and zh_pinyin_map:
                    tone = lazy_pinyin(ch, style=Style.TONE3)[0]
                    plain = lazy_pinyin(ch, style=Style.NORMAL)[0]
                    if tone in zh_pinyin_map:
                        char_toks.append(len(toks))
                        toks.append(zh_pinyin_map[tone])
                    elif plain in zh_pinyin_map:
                        char_toks.append(len(toks))
                        toks.append(zh_pinyin_map[plain])
                    else:
                        char_toks.append(None)
                else:
                    char_toks.append(None)
            if len(simplified) == len(raw):
                _append_char_units(units, pending, raw, char_toks)
        elif language == "ja":
            import jaconv

            cursor = 0
            for word in _get_ja_tagger()(raw):
                surface = word.surface
                pos = raw.find(surface, cursor)
                if pos > cursor:
                    _add_unit(units, pending, raw[cursor:pos], None)
                if pos >= 0:
                    cursor = pos + len(surface)
                surf = surface.upper()
                if any("\u4e00" <= ch <= "\u9fff" and ch not in vocab for ch in surf):
                    reading = jaconv.kata2hira(word.feature.kana or surf)
                    u_start = len(toks)
                    toks.extend(vocab[c] for c in reading if c in vocab and c != "|")
                    if len(toks) > u_start:
                        u_end = len(toks) - 1
                        for k, ch in enumerate(surface):
                            _add_unit(units, pending, ch, u_start, u_end, k / len(surface))
                    else:
                        _add_unit(units, pending, surface, None)
                else:
                    char_toks = []
                    for ch in surf:
                        if ch in vocab and ch != "|":
                            char_toks.append(len(toks))
                            toks.append(vocab[ch])
                        else:
                            char_toks.append(None)
                    if len(surf) == len(surface):
                        _append_char_units(units, pending, surface, char_toks)
                    else:
                        valid = [t for t in char_toks if t is not None]
                        _add_unit(units, pending, surface, valid[0] if valid else None, valid[-1] if valid else None)
            if cursor < len(raw):
                _add_unit(units, pending, raw[cursor:], None)

        if not toks:
            line_ranges.append(None)
            line_units.append(())
            continue
        if tokens and sep_id is not None and language == "en":
            tokens.append(sep_id)
        start_i = len(tokens)
        tokens.extend(toks)
        line_ranges.append((start_i, len(tokens) - 1))
        if units and "".join(u[0] for u in units) == raw:
            line_units.append(tuple((u[0], start_i + u[1], start_i + u[2], u[3]) for u in units))
        else:
            line_units.append(())

    return tokens, line_ranges, line_units


def encode_lines(
    lines: list[str],
    language: str,
    vocab: dict[str, int],
    *,
    zh_pinyin_map: dict[str, int] | None = None,
) -> tuple[list[int], list[tuple[int, int] | None]]:
    """Convert lyric lines to CTC target token IDs and per-line (start_idx, end_idx) spans."""
    tokens, line_ranges, _ = _encode_lines_with_units(lines, language, vocab, zh_pinyin_map=zh_pinyin_map)
    return tokens, line_ranges


def load_ctc(
    language: str,
    device: str = "cuda",
    *,
    on_stage: Callable[[str], None] | None = None,
) -> tuple[Any, Any, dict[str, int] | None] | None:
    """Load (model, processor, zh_pinyin_map) for a Tier-1 language, or None if unsupported."""
    model_id = CTC_MODELS.get(language)
    if model_id is None:
        return None
    downloading = on_stage is not None and not is_ctc_cached(language)
    if downloading and on_stage is not None:
        size_gb = CTC_MODEL_SIZES_MB[language] / 1000
        on_stage(f"3/3 Downloading {CTC_MODEL_LABELS[language]} (~{size_gb:.1f} GB)...")
    from transformers import AutoModelForCTC, AutoProcessor

    processor = AutoProcessor.from_pretrained(model_id)
    model = AutoModelForCTC.from_pretrained(model_id).to(device).eval()
    if downloading and on_stage is not None:
        on_stage("3/3 Aligning lyrics")
    zh_py = build_zh_pinyin_map(processor.tokenizer.get_vocab()) if language == "zh" else None
    return model, processor, zh_py


def _chunked_emissions(model: Any, processor: Any, wav: Any, device: str) -> Any:
    """Compute log-softmax CTC emissions in 30s±2s overlapped chunks to cap VRAM well under 8 GB."""
    import torch

    n = wav.shape[0]
    chunk_len = CHUNK_SECONDS * SAMPLE_RATE
    overlap_len = OVERLAP_SECONDS * SAMPLE_RATE
    if n <= chunk_len:
        with torch.inference_mode():
            inp = processor(wav.numpy(), sampling_rate=SAMPLE_RATE, return_tensors="pt").input_values.to(device)
            return torch.log_softmax(model(inp).logits, dim=-1).cpu()

    pieces = []
    pos = 0
    while pos < n:
        win_start = max(0, pos - overlap_len)
        win_end = min(n, pos + chunk_len + overlap_len)
        seg = wav[win_start:win_end]
        if seg.shape[0] < 400:
            break
        with torch.inference_mode():
            inp = processor(seg.numpy(), sampling_rate=SAMPLE_RATE, return_tensors="pt").input_values.to(device)
            em = torch.log_softmax(model(inp).logits, dim=-1).cpu()
        frames = em.shape[1]
        seg_samples = seg.shape[0]
        f0 = int(round((pos - win_start) / seg_samples * frames))
        f1 = int(round((min(n, pos + chunk_len) - win_start) / seg_samples * frames))
        pieces.append(em[:, f0:f1, :])
        pos += chunk_len
    return torch.cat(pieces, dim=1)


def align_ctc(
    vocals: Path,
    lines: list[str],
    language: str,
    device: str = "cuda",
    *,
    bundle: tuple[Any, Any, dict[str, int] | None] | None = None,
    on_stage: Callable[[str], None] | None = None,
) -> Timed:
    """Force-align lyric lines to separated vocals using global monotonic CTC Viterbi DP."""
    import soundfile as sf
    import torch
    import torchaudio.functional as F

    loaded = bundle if bundle is not None else load_ctc(language, device=device, on_stage=on_stage)
    if loaded is None:
        raise ValueError(f"No CTC model configured for language {language!r}")
    model, processor, zh_py = loaded

    audio, sr = sf.read(str(vocals), dtype="float32")
    if audio.ndim > 1:
        audio = audio.mean(axis=1)
    wav = torch.from_numpy(audio)
    if sr != SAMPLE_RATE:
        wav = F.resample(wav, sr, SAMPLE_RATE)

    emissions = _chunked_emissions(model, processor, wav, device)
    vocab = processor.tokenizer.get_vocab()
    blank_id = processor.tokenizer.pad_token_id
    tokens, line_ranges, line_units = _encode_lines_with_units(lines, language, vocab, zh_pinyin_map=zh_py)
    if not tokens:
        return [TimedLine(0.0, 0.0, line) for line in lines]

    alignments, scores = F.forced_align(emissions, torch.tensor([tokens], dtype=torch.int32), blank=blank_id)
    spans = F.merge_tokens(alignments[0], scores[0])
    ratio = wav.shape[0] / emissions.shape[1] / SAMPLE_RATE

    timed: Timed = []
    for line, span_range, units in zip(lines, line_ranges, line_units):
        if span_range is None or span_range[0] >= len(spans):
            prev = timed[-1].end if timed else 0.0
            timed.append(TimedLine(prev, prev, line))
            continue
        end_idx = min(span_range[1], len(spans) - 1)
        start_t = spans[span_range[0]].start * ratio
        end_t = max(start_t, spans[end_idx].end * ratio)
        line_spans = spans[span_range[0] : end_idx + 1]
        conf = sum(math.exp(sp.score) for sp in line_spans) / len(line_spans) if line_spans else 0.0
        words: tuple[tuple[float, str], ...] = ()
        if units and end_t > start_t and conf >= CTC_WORD_CONFIDENCE.get(language, 0.3):
            built: list[tuple[float, str]] = []
            prev_t = start_t
            for text, u_start, u_end, frac in units:
                if u_start >= len(spans):
                    t = prev_t
                else:
                    s0 = spans[u_start].start * ratio
                    e0 = spans[min(u_end, len(spans) - 1)].end * ratio
                    t = s0 + frac * max(0.0, e0 - s0)
                t = max(prev_t, min(end_t, t))
                built.append((t, text))
                prev_t = t
            words = tuple(built)
        timed.append(TimedLine(start_t, end_t, line, words))
    return timed


def _map_words(
    words: tuple[tuple[float, str], ...],
    old_start: float,
    old_end: float,
    new_start: float,
    new_end: float,
) -> tuple[tuple[float, str], ...]:
    if not words:
        return ()
    old_span = old_end - old_start
    new_span = max(0.0, new_end - new_start)
    mapped: list[tuple[float, str]] = []
    prev = new_start
    for t, text in words:
        mt = new_start + ((t - old_start) / old_span) * new_span if old_span > 0 else new_start
        mt = max(prev, min(new_end, mt))
        mapped.append((mt, text))
        prev = mt
    return tuple(mapped)


def fuse_whisper_ctc(whisper_timed: Timed, ctc_timed: Timed, *, max_gap: float = CONSENSUS_MAX_GAP) -> Timed:
    """Average Whisper and CTC line starts when they agree within `max_gap` to cancel opposite biases.
    Lines where they disagreed (or either side had untrusted words) drop Word Timing."""
    out: Timed = []
    for w_line, c_line in zip(whisper_timed, ctc_timed):
        ws, we, line = w_line.start, w_line.end, w_line.text
        cs, ce = c_line.start, c_line.end
        if abs(cs - ws) <= max_gap:
            start = 0.5 * (cs + ws)
            end = max(start, 0.5 * (ce + we))
            words = _map_words(c_line.words, cs, ce, start, end) if (w_line.words and c_line.words) else ()
            out.append(TimedLine(start, end, line, words))
        else:
            out.append(TimedLine(ws, we, line))
    # Enforce monotonic starts after fusion.
    for i in range(1, len(out)):
        if out[i].start < out[i - 1].start:
            s = out[i - 1].start
            e = max(s, out[i].end)
            words = _map_words(out[i].words, out[i].start, out[i].end, s, e) if out[i].words else ()
            out[i] = TimedLine(s, e, out[i].text, words)
    return out
