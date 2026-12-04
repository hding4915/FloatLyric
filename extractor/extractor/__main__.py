"""extractor --artist <artist> --title <title> --duration <seconds> <plain-lyrics.txt> -o <out.lrc>

Exit 0 with a Synced .lrc written to -o, or non-zero with a one-line reason on stderr.
"""
from __future__ import annotations

import argparse
import sys
from pathlib import Path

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

    if not torch.cuda.is_available():
        raise Failure("CUDA unavailable")


def run(args: argparse.Namespace) -> None:
    if not args.lyrics.is_file():
        raise Failure(f"Lyrics file not found: {args.lyrics}")
    require_cuda()
    try:
        audio = fetch_official_audio(args.artist, args.title, args.duration)
    except YouTubeSourceError as error:
        raise Failure(str(error)) from error
    print(f"{'Reused' if audio.reused else 'Downloaded'} {audio.video_id}: {audio.audio_path}")
    # Next steps (#17): demucs vocals, stable-ts alignment, write args.output.
    raise Failure("Alignment not implemented yet")


def main(argv: list[str] | None = None) -> int:
    sys.stderr.reconfigure(encoding="utf-8")  # FloatLyric decodes stderr as UTF-8
    args = parse_args(argv)
    try:
        run(args)
    except Failure as error:
        print(" ".join(str(error).split()), file=sys.stderr)  # keep it to one line
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
