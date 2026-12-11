"""Use a local audio file instead of YouTube, cached by content hash so its vocal stem is separated once."""
from __future__ import annotations

import hashlib
import json
import os
import shutil
from dataclasses import dataclass
from pathlib import Path

from .youtube_source import data_dir

HASH_CHARS = 16  # of the SHA-256 hex digest: plenty to tell a user's audio files apart


class LocalAudioError(RuntimeError):
    """A failure whose message is shown to the user as the extractor's one-line reason."""


@dataclass(frozen=True)
class LocalAudioResult:
    digest: str
    audio_path: Path
    reused: bool


def file_digest(path: Path) -> str:
    sha = hashlib.sha256()
    with path.open("rb") as source:
        while chunk := source.read(1 << 20):
            sha.update(chunk)
    return sha.hexdigest()


def local_audio(path: Path, *, data_root: Path | None = None) -> LocalAudioResult:
    """Place `path` at media/local/<hash>/source<ext> in the cache; separate_vocals caches its stem beside it."""
    try:
        if not path.is_file() or path.stat().st_size == 0:
            raise LocalAudioError(f"Audio file not found or empty: {path}")
        digest = file_digest(path)[:HASH_CHARS]
    except OSError as error:
        raise LocalAudioError(f"Cannot read the audio file: {error}") from error
    media_dir = data_dir(data_root) / "media" / "local" / digest
    cached = media_dir / f"source{path.suffix.lower()}"
    if cached.is_file() and cached.stat().st_size == path.stat().st_size:
        return LocalAudioResult(digest, cached, reused=True)
    media_dir.mkdir(parents=True, exist_ok=True)
    partial = media_dir / f"source.part{path.suffix.lower()}"
    try:
        partial.unlink(missing_ok=True)
        try:
            os.link(path, partial)  # same volume: no copy
        except OSError:
            shutil.copyfile(path, partial)
        partial.replace(cached)
        (media_dir / "metadata.json").write_text(
            json.dumps({"source": str(path), "sha256_prefix": digest}, ensure_ascii=False, indent=2), encoding="utf-8")
    except OSError as error:
        raise LocalAudioError(f"Cannot cache the audio file: {error}") from error
    return LocalAudioResult(digest, cached, reused=False)
