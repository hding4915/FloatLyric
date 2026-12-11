"""extractor --artist <artist> --title <title> --duration <seconds> <plain-lyrics.txt> -o <out.lrc>
extractor --audio <file> [--duration <seconds>] <plain-lyrics.txt> -o <out.lrc>

--audio skips the YouTube search and download and aligns to a local audio file instead.

Exit 0 with a Synced .lrc written to -o, or non-zero with a one-line reason on stderr.
"""
from __future__ import annotations

import argparse
import contextlib
import io
import sys
from pathlib import Path

from .align import (AlignmentError, WHISPER_MODEL, align_lines, list_models, missing_models, resolve_device, separate_vocals,
                    stem_duration)
from .local_source import LocalAudioError, local_audio
from .lyrics import clean_lines, detect_language, format_lrc
from .youtube_source import YouTubeSourceError, fetch_official_audio


class Failure(Exception):
    """A one-line reason FloatLyric shows the user."""


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(prog="extractor", description="Generate Synced Lyrics from a track's official YouTube audio.")
    parser.add_argument("--list-models", action="store_true", help="print available models (<name>\\t<0|1>) and exit")
    parser.add_argument("--check-missing", action="store_true", help="print uncached models (<name>\\t<mb>) for lyrics and exit")
    parser.add_argument("--model", default=WHISPER_MODEL, help="faster-whisper model name or Hugging Face repo ID")
    parser.add_argument("--device", choices=("auto", "cuda", "cpu"), default="auto", help="compute device")
    parser.add_argument("--artist")
    parser.add_argument("--title")
    parser.add_argument("--duration", type=int, help="track length in whole seconds (with --audio: read from the audio when omitted)")
    parser.add_argument("--audio", type=Path, help="local audio file to align to instead of searching YouTube")
    parser.add_argument("lyrics", nargs="?", type=Path, help="Plain Lyrics text file")
    parser.add_argument("-o", "--output", type=Path, help="Synced .lrc to write")
    args = parser.parse_args(argv)
    if args.check_missing:
        if args.lyrics is None:
            parser.error("the following arguments are required: lyrics")
    elif not args.list_models:
        needed = [("lyrics", args.lyrics), ("-o/--output", args.output)]
        if args.audio is None:  # only the YouTube search needs the track's identity
            needed = [("--artist", args.artist), ("--title", args.title), ("--duration", args.duration), *needed]
        missing = [flag for flag, val in needed if val is None]
        if missing:
            parser.error(f"the following arguments are required: {', '.join(missing)}")
    return args


def stage(text: str) -> None:
    """One progress line on stdout, which FloatLyric shows while the extractor runs."""
    print(text, file=sys.__stdout__, flush=True)


def run(args: argparse.Namespace) -> None:
    if args.list_models:
        for name, cached in list_models():
            stage(f"{name}\t{1 if cached else 0}")
        return
    try:
        lines = clean_lines(args.lyrics.read_text(encoding="utf-8"))
    except OSError as error:
        raise Failure(f"Cannot read the Plain Lyrics file: {error}") from error
    if args.check_missing:
        if not lines:
            return
        try:
            device = resolve_device(args.device)
        except AlignmentError as error:
            raise Failure(str(error)) from error
        for name, size_mb in missing_models(detect_language(lines), model_name=args.model, device=device):
            stage(f"{name}\t{size_mb}")
        return
    if not lines:
        raise Failure("The Plain Lyrics have no lines to align")
    try:
        device = resolve_device(args.device)
        stage("1/3 Finding the audio")
        if args.audio is not None:
            audio_path = local_audio(args.audio).audio_path
        else:
            audio_path = fetch_official_audio(args.artist, args.title, args.duration).audio_path
        stage("2/3 Separating vocals")
        vocals = separate_vocals(audio_path, device=device, on_stage=stage)
        stage("3/3 Aligning lyrics")
        timed = align_lines(vocals, lines, detect_language(lines), model_name=args.model, device=device, on_stage=stage)
    except (YouTubeSourceError, LocalAudioError, AlignmentError) as error:
        raise Failure(str(error)) from error
    track_end = args.duration if args.duration is not None else stem_duration(vocals)
    args.output.write_text(format_lrc(timed, track_end=track_end), encoding="utf-8")


def main(argv: list[str] | None = None) -> int:
    sys.stderr.reconfigure(encoding="utf-8")  # FloatLyric decodes stderr as UTF-8
    args = parse_args(argv)
    try:
        # Libraries' progress bars and warnings would land in front of the reason FloatLyric shows,
        # and their prints among the stage lines.
        with contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()):
            run(args)
    except Exception as error:  # anything, even a bug, ends as one line: FloatLyric shows all of stderr
        reason = str(error) if isinstance(error, Failure) else f"{type(error).__name__}: {error}"
        print(" ".join(reason.split()), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
