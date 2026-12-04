"""extractor --artist <artist> --title <title> --duration <seconds> <plain-lyrics.txt> -o <out.lrc>

Exit 0 with a Synced .lrc written to -o, or non-zero with a one-line reason on stderr.
"""
from __future__ import annotations

import argparse
import contextlib
import io
import sys
from pathlib import Path

from .align import AlignmentError, align_lines, separate_vocals
from .lyrics import clean_lines, detect_language, format_lrc
from .youtube_source import YouTubeSourceError, fetch_official_audio


class Failure(Exception):
    """A one-line reason FloatLyric shows the user."""


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(prog="extractor", description="Generate Synced Lyrics from a track's official YouTube audio.")
    parser.add_argument("--artist", required=True)
    parser.add_argument("--title", required=True)
    parser.add_argument("--duration", required=True, type=int, help="track length in whole seconds")
    parser.add_argument("lyrics", type=Path, help="Plain Lyrics text file")
    parser.add_argument("-o", "--output", required=True, type=Path, help="Synced .lrc to write")
    return parser.parse_args(argv)


def require_cuda() -> None:
    import torch  # heavy; imported only once arguments are valid

    try:  # a real kernel launch, so a build without this GPU's kernels fails here too
        torch.ones(1, device="cuda").add_(1).item()
    except (AssertionError, RuntimeError) as error:
        raise Failure("CUDA unavailable") from error


def stage(text: str) -> None:
    """One progress line on stdout, which FloatLyric shows while the extractor runs."""
    print(text, file=sys.__stdout__, flush=True)


def run(args: argparse.Namespace) -> None:
    try:
        lines = clean_lines(args.lyrics.read_text(encoding="utf-8"))
    except OSError as error:
        raise Failure(f"Cannot read the Plain Lyrics file: {error}") from error
    if not lines:
        raise Failure("The Plain Lyrics have no lines to align")
    require_cuda()
    try:
        stage("1/3 Finding the audio")
        audio = fetch_official_audio(args.artist, args.title, args.duration)
        stage("2/3 Separating vocals")
        vocals = separate_vocals(audio.audio_path)
        stage("3/3 Aligning lyrics")
        timed = align_lines(vocals, lines, detect_language(lines))
    except (YouTubeSourceError, AlignmentError) as error:
        raise Failure(str(error)) from error
    args.output.write_text(format_lrc(timed, track_end=args.duration), encoding="utf-8")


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
