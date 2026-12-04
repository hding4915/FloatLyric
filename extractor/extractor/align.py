"""The model steps: demucs vocal separation, then stable-ts forced alignment on CUDA."""
from __future__ import annotations

import warnings
from pathlib import Path

WHISPER_MODEL = "large-v3"  # faster-whisper; reuses the Hugging Face cache, no openai-whisper checkpoint
# Share of words that may come back with zero duration before stable-ts aborts. The spec leaves the value open;
# shortcut: a guess, tune it once eval.py has numbers.
FAILURE_THRESHOLD = 0.3


class AlignmentError(RuntimeError):
    pass


def separate_vocals(audio: Path) -> Path:
    """htdemucs vocals, cached as vocals.wav next to the audio so re-runs skip separation."""
    vocals = audio.with_name("vocals.wav")
    if vocals.is_file() and vocals.stat().st_size:
        return vocals
    from demucs.api import Separator, save_audio

    separator = Separator(model="htdemucs", device="cuda")
    _, stems = separator.separate_audio_file(audio)
    partial = audio.with_name("vocals.tmp.wav")  # save_audio picks the format from the suffix
    save_audio(stems["vocals"], partial, samplerate=separator.samplerate)
    partial.replace(vocals)
    return vocals


def align_lines(vocals: Path, lines: list[str], language: str) -> list[tuple[float, float, str]]:
    """(start, end, line) per line, from its first word's start and last word's end; never segment times."""
    import stable_whisper

    model = stable_whisper.load_faster_whisper(WHISPER_MODEL, device="cuda", compute_type="float16")
    # stable-ts reports an aborted alignment only as a warning.
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        result = model.align(str(vocals), "\n".join(lines), language=language, original_split=True,
                             regroup=False, failure_threshold=FAILURE_THRESHOLD, verbose=None)
    aborted = [str(w.message) for w in caught if str(w.message).startswith(("Alignment aborted", "Failed to align text"))]
    if result is None or aborted:
        raise AlignmentError(aborted[0] if aborted else "Failed to align text.")
    # original_split=True keeps one segment per input line.
    segments = result.segments
    if len(segments) != len(lines) or any(not s.words for s in segments):
        raise AlignmentError(f"Alignment placed {len(segments)} of {len(lines)} lines")
    return [(s.words[0].start, s.words[-1].end, line) for s, line in zip(segments, lines)]
