"""The model steps: BS-RoFormer (CUDA) / demucs (CPU) vocal separation, then CTC / stable-ts forced alignment."""
from __future__ import annotations

import subprocess
import tempfile
import warnings
from pathlib import Path

from .ctc import CTC_MODELS, align_ctc, fuse_whisper_ctc
from .youtube_source import data_dir

WHISPER_MODEL = "large-v3"  # faster-whisper; reuses the Hugging Face cache, no openai-whisper checkpoint
BS_ROFORMER_MODEL = "model_bs_roformer_ep_317_sdr_12.9755.ckpt"
# Share of words that may come back with zero duration before stable-ts aborts. The spec leaves the value open;
# shortcut: a guess, tune it once eval.py has numbers.
FAILURE_THRESHOLD = 0.3
# A line whose words average below this was likely placed on the wrong audio (塵外客: misplaced lines 0.05,
# every correct one 0.29 or more). shortcut: tuned on one song plus the eval set; retune with eval.py.
LOW_CONFIDENCE = 0.15
# Neighbour of a silent misplaced line (e.g. dragged into an instrumental break) is included in the same realign run.
NEIGHBOUR_LOW_CONFIDENCE = 0.35
SILENT_RMS = 0.015
STRETCHED_WORD_SECONDS = 1.0
SAMPLE_RATE = 16000  # what stable-ts expects for an audio array


class AlignmentError(RuntimeError):
    pass


def cuda_available() -> bool:
    """True when a real CUDA kernel launch succeeds (catches builds missing this GPU's kernels)."""
    import torch  # heavy; imported only when probing CUDA

    try:
        torch.ones(1, device="cuda").add_(1).item()
    except (AssertionError, RuntimeError):
        return False
    return True


def resolve_device(requested: str) -> str:
    """Resolve 'auto' / 'cuda' / 'cpu' to 'cuda' or 'cpu'."""
    if requested == "cpu":
        return "cpu"
    if cuda_available():
        return "cuda"
    if requested == "cuda":
        raise AlignmentError("CUDA unavailable")
    return "cpu"


def list_models() -> list[tuple[str, bool]]:
    """Available faster-whisper models (deduplicated by HF repo ID) with local cache status."""
    from faster_whisper import available_models
    from faster_whisper.utils import _MODELS
    from huggingface_hub import try_to_load_from_cache

    seen_repos: set[str] = set()
    out: list[tuple[str, bool]] = []
    for name in available_models():
        repo_id = _MODELS.get(name, name)
        if repo_id in seen_repos:
            continue
        seen_repos.add(repo_id)
        cached = isinstance(try_to_load_from_cache(repo_id, "model.bin"), str)
        out.append((name, cached))
    return out


def separate_vocals(audio: Path, device: str = "cuda") -> Path:
    """Separate vocals (BS-RoFormer on CUDA cached as vocals_bs.wav; htdemucs on CPU cached as vocals.wav)."""
    if device == "cuda":
        return _separate_bs_roformer(audio)
    return _separate_htdemucs(audio, device=device)


def _separate_bs_roformer(audio: Path) -> Path:
    """BS-RoFormer vocals (+4 dB SDR over htdemucs), cached as vocals_bs.wav next to the audio."""
    vocals = audio.with_name("vocals_bs.wav")
    if vocals.is_file() and vocals.stat().st_size:
        return vocals
    from audio_separator.separator import Separator

    model_dir = data_dir() / "models" / "roformer"
    model_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="floatlyric-bs-") as tmp:
        tmp_dir = Path(tmp)
        wav_in = audio
        if audio.suffix.lower() != ".wav":
            wav_in = tmp_dir / "in.wav"
            subprocess.run(
                ["ffmpeg", "-y", "-i", str(audio), "-ar", "44100", "-ac", "2", str(wav_in)],
                check=True,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
        sep = Separator(
            model_file_dir=str(model_dir),
            output_dir=str(tmp_dir),
            output_format="WAV",
            output_single_stem="Vocals",
            use_autocast=True,
            mdxc_params={"overlap": 2},
        )
        sep.load_model(model_filename=BS_ROFORMER_MODEL)
        # Short custom output name avoids Windows MAX_PATH failures in deep cache directories.
        files = sep.separate(str(wav_in), custom_output_names={"Vocals": "vocals"})
        out_path = Path(files[0]) if Path(files[0]).is_absolute() else tmp_dir / files[0]
        partial = audio.with_name("vocals_bs.tmp.wav")
        partial.write_bytes(out_path.read_bytes())
        partial.replace(vocals)
    return vocals


def _separate_htdemucs(audio: Path, device: str = "cpu") -> Path:
    """htdemucs vocals, cached as vocals.wav next to the audio so re-runs skip separation."""
    vocals = audio.with_name("vocals.wav")
    if vocals.is_file() and vocals.stat().st_size:
        return vocals
    from demucs.api import Separator, save_audio

    separator = Separator(model="htdemucs", device=device)
    _, stems = separator.separate_audio_file(audio)
    partial = audio.with_name("vocals.tmp.wav")  # save_audio picks the format from the suffix
    save_audio(stems["vocals"], partial, samplerate=separator.samplerate)
    partial.replace(vocals)
    return vocals


Timed = list[tuple[float, float, str]]


def _failed(line: tuple[float, float, str]) -> bool:
    return line[1] - line[0] == 0  # how stable-ts marks a line it could not place


def patch_failed_lines(first: Timed, retry: Timed) -> Timed:
    """`first`, with each failed line's time taken from `retry` when it placed that line between its neighbours."""
    out = list(first)
    for i, line in enumerate(first):
        if not _failed(line) or _failed(retry[i]):
            continue
        prev_start = out[i - 1][0] if i else 0.0
        next_start = first[i + 1][0] if i + 1 < len(first) else float("inf")
        if prev_start <= retry[i][0] <= next_start:
            out[i] = retry[i]
    return out


def align_lines(vocals: Path, lines: list[str], language: str, model_name: str = WHISPER_MODEL, device: str = "cuda", *,
                model=None, ctc_bundle=None) -> Timed:
    """(start, end, line) per line. Uses HuBERT CTC for English, Whisper+CTC consensus for zh/ja, Whisper otherwise."""
    if language == "en":
        return align_ctc(vocals, lines, language, device=device, bundle=ctc_bundle)
    try:
        whisper_timed = _align_whisper(vocals, lines, language, model_name=model_name, device=device, model=model)
    except AlignmentError:
        if language in CTC_MODELS:
            return align_ctc(vocals, lines, language, device=device, bundle=ctc_bundle)
        raise
    if language in CTC_MODELS:
        try:
            ctc_timed = align_ctc(vocals, lines, language, device=device, bundle=ctc_bundle)
            return fuse_whisper_ctc(whisper_timed, ctc_timed)
        except Exception:
            return whisper_timed
    return whisper_timed


def _align_whisper(vocals: Path, lines: list[str], language: str, model_name: str = WHISPER_MODEL, device: str = "cuda", *,
                   model=None) -> Timed:
    """(start, end, line) per line via stable-ts forced alignment, from first word start and last word end."""
    if model is None:
        import stable_whisper

        # int8 quantization degrades cross-attention weights used by forced alignment, causing high word-failure rates.
        compute_type = "float16" if device == "cuda" else "float32"
        model = stable_whisper.load_faster_whisper(model_name, device=device, compute_type=compute_type)
    vad = True
    words = _align(model, vocals, lines, language, vad=vad)
    timed = to_timed(words, lines)
    if any(map(_failed, timed)):
        # Silero VAD can drop soft/ethereal singing as silence, collapsing those lines to zero duration
        # and squeezing neighbours; retry without VAD and keep it when it places more lines confidently.
        try:
            plain_words = _align(model, vocals, lines, language, vad=False)
            plain_timed = to_timed(plain_words, lines)
            if (sum(map(_failed, plain_timed)) < sum(map(_failed, timed))
                    and sum(map(confidence, plain_words)) >= sum(map(confidence, words))):
                words, timed, vad = plain_words, plain_timed, False
        except AlignmentError:
            pass
    if any(map(_failed, timed)):
        # A long held word (e.g. a sung "Endlessly") can exceed stable-ts's word-duration caps and come back
        # with zero duration; without the caps it lands, but other lines got worse, so only failed lines take it.
        try:
            retry = to_timed(_align(model, vocals, lines, language, vad=vad, word_dur_factor=None, max_word_dur=None), lines)
            timed = patch_failed_lines(timed, retry)
        except AlignmentError:
            pass  # the uncapped retry can abort where the first pass didn't; keep the first pass
    return _realign_unsure(model, vocals, lines, language, timed, [confidence(ws) for ws in words], vad=vad)


Words = list[tuple[float, float, float]]  # (start, end, probability) per word of one line


def confidence(words: Words) -> float:
    return sum(p for *_, p in words) / len(words)


def line_start(words: Words) -> float:
    """The first word's start, unless that word swallowed the silence before the line (斬 stretched over
    100.4–101.8 s for a line sung at 101.9 s): then its end minus the line's typical word length."""
    first_start, first_end, _ = words[0]
    typical = sorted(end - start for start, end, _ in words)[len(words) // 2]
    if first_end - first_start > max(STRETCHED_WORD_SECONDS, 2 * typical):
        return first_end - typical
    return first_start


def to_timed(words: list[Words], lines: list[str]) -> Timed:
    return [(line_start(ws), ws[-1][1], line) for ws, line in zip(words, lines)]


def unsure_runs(confidences: list[float], *, silent: list[bool] | None = None) -> list[tuple[int, int]]:
    """[i, j) ranges of consecutive lines placed with low confidence or on near-silent vocals."""
    n = len(confidences)
    flags = [c < LOW_CONFIDENCE for c in confidences]
    if silent is not None:
        for i, is_silent in enumerate(silent):
            if is_silent:
                flags[i] = True
                # Include an immediately following low-confidence line dragged along with a silent misplaced line.
                if i + 1 < n and confidences[i + 1] < NEIGHBOUR_LOW_CONFIDENCE:
                    flags[i + 1] = True
    runs, start = [], None
    for i, bad in enumerate([*flags, False]):
        if bad and start is None:
            start = i
        elif not bad and start is not None:
            runs.append((start, i))
            start = None
    return runs


def _realign_unsure(model, vocals: Path, lines: list[str], language: str, timed: Timed, confidences: list[float], *,
                    vad: bool = True) -> Timed:
    """Aligns each run of low-confidence or silent lines again, inside the gap between its confident neighbours.

    Humming or instrument bleed in a long break can pull the next verse into the break (塵外客: 山中影不知晨昏
    at 1:56 instead of 2:26); boxed in by the lines around it, it lands where it is sung."""
    audio = None
    silent: list[bool] | None = None
    if vocals.is_file():
        import numpy as np
        from stable_whisper.audio import load_audio

        audio = load_audio(str(vocals), sr=SAMPLE_RATE, verbose=None)
        silent = []
        for s, _, _ in timed:
            seg = audio[max(0, int(s * SAMPLE_RATE)) : min(len(audio), int((s + 0.6) * SAMPLE_RATE))]
            rms = float(np.sqrt(np.mean(seg * seg))) if len(seg) else 0.0
            silent.append(rms < SILENT_RMS)
    runs = unsure_runs(confidences, silent=silent)
    if not runs:
        return timed
    if audio is None:
        from stable_whisper.audio import load_audio

        audio = load_audio(str(vocals), sr=SAMPLE_RATE, verbose=None)
    out = list(timed)
    for i, j in runs:
        start = out[i - 1][1] if i else 0.0
        end = out[j][0] if j < len(out) else len(audio) / SAMPLE_RATE
        if end - start < 1.0:
            continue
        try:
            words = _align(model, audio[int(start * SAMPLE_RATE):int(end * SAMPLE_RATE)], lines[i:j], language, vad=vad)
        except AlignmentError:
            continue
        if sum(map(confidence, words)) > sum(confidences[i:j]):
            out[i:j] = [(s + start, e + start, line) for s, e, line in to_timed(words, lines[i:j])]
    return out


def _align(model, audio, lines: list[str], language: str, *, vad: bool = True, **options) -> list[Words]:
    # stable-ts reports an aborted alignment only as a warning.
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        # vad: Silero VAD keeps words out of instrumental stretches (12 → 4 misplaced lines on 塵外客).
        result = model.align(str(audio) if isinstance(audio, Path) else audio, "\n".join(lines), language=language,
                             original_split=True, regroup=False, failure_threshold=FAILURE_THRESHOLD, verbose=None,
                             vad=vad, **options)
    aborted = [str(w.message) for w in caught if str(w.message).startswith(("Alignment aborted", "Failed to align text"))]
    if result is None or aborted:
        raise AlignmentError(aborted[0] if aborted else "Failed to align text.")
    # original_split=True keeps one segment per input line.
    segments = result.segments
    if len(segments) != len(lines) or any(not s.words for s in segments):
        raise AlignmentError(f"Alignment placed {len(segments)} of {len(lines)} lines")
    return [[(w.start, w.end, w.probability) for w in s.words] for s in segments]
