# Lyric Extractor: force-align known lyrics to separated vocals from YouTube official audio

The Lyric Extractor gets the track's audio from YouTube's official uploads (description starts "Provided to YouTube by", or an "<artist> - Topic" channel, with a duration within 2 s of the track's). It separates the vocals with demucs and force-aligns the Plain Lyrics FloatLyric passes in onto those vocals with stable-ts. Each line's start and end come from the first and last word's timestamps. No LLM and no free transcription.

The earlier tool, SpeechTimestamp (faster-whisper + Groq LLM), got times wrong for four reasons, and this design removes each one:

1. Line times came from Whisper's segment times, even though word-level timestamps were available.
2. When one segment matched several lyric lines, its time was split between them by character count.
3. With no vocal separation, VAD off and `condition_on_previous_text=True`, intros and outros produced hallucinated segments.
4. Each segment's start was forced to come after the previous segment's end.

## Considered options

- **Transcribe, then match the text to the lyrics** (SpeechTimestamp's approach): the transcript's errors and segment boundaries leak into the timing. Rejected.
- **whisperx (wav2vec2 CTC alignment)**: usually more accurate for English, but needs a separate wav2vec2 model for each language, and the Chinese and Japanese ones are community models. Kept as the fallback if stable-ts misses the accuracy bar for English songs.
- **Record Spotify playback (WASAPI loopback)**: always matches the user's exact track, but takes the track's full length in real time and has more ways to fail. Deferred as a fallback for tracks with no matching YouTube upload.

## Consequences

The extractor defaults to `auto` device selection: it checks CUDA with a real kernel launch and falls back to CPU (`float32` for faster-whisper, since `int8` degrades forced-alignment cross-attention) when CUDA is unavailable; `cuda` fails fast as before, and `cpu` forces CPU. `pyproject.toml` stays on the single `pytorch-cu128` index (which also runs on CPU, at the cost of a larger install). Vocal separation stays always on to keep alignment accuracy. A YouTube upload whose intro is longer or shorter than Spotify's shifts every line by the same amount; the per-track Offset corrects that. Tracks with no official YouTube upload can't be extracted until the Spotify fallback exists.
