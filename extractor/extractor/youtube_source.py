"""Find and download a track's official YouTube audio, cached per video id.

Ported from SpeechTimestamp's youtube_source.py: yt-dlp with a private, pinned
and checksum-verified Deno runtime for YouTube's JS challenges.
"""
from __future__ import annotations

import hashlib
import importlib
import json
import os
import re
import shutil
import tempfile
import urllib.request
import zipfile
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from pathlib import Path, PurePosixPath, PureWindowsPath
from typing import Any

from .search import MAX_DURATION_GAP, pick_official

# Pinned so an upgrade is reviewed rather than silently changing the fetched executable.
DENO_VERSION = "v2.9.5"
DENO_ARCHIVE_NAME = "deno-x86_64-pc-windows-msvc.zip"
DENO_ARCHIVE_URL = f"https://github.com/denoland/deno/releases/download/{DENO_VERSION}/{DENO_ARCHIVE_NAME}"
DENO_CHECKSUM_URL = f"{DENO_ARCHIVE_URL}.sha256sum"
SEARCH_RESULTS = 10


class YouTubeSourceError(RuntimeError):
    """A failure whose message is shown to the user as the extractor's one-line reason."""


@dataclass(frozen=True)
class YouTubeSourceResult:
    video_id: str
    title: str
    audio_path: Path
    duration_seconds: float | None
    reused: bool


YdlFactory = Callable[[dict[str, Any]], Any]
FetchBytes = Callable[[str], bytes]


def data_dir(data_root: Path | None = None) -> Path:
    if data_root is not None:
        return Path(data_root)
    base = Path(os.environ.get("LOCALAPPDATA", Path.home() / "AppData" / "Local"))
    return base / "FloatLyric" / "extractor"


def _fetch_bytes(url: str) -> bytes:
    with urllib.request.urlopen(url, timeout=120) as response:
        return response.read()


def _checksum_from_manifest(manifest: bytes, archive_name: str) -> str:
    lines = manifest.decode("utf-8", errors="replace").splitlines()
    for raw_line in lines:
        fields = raw_line.strip().split()
        if len(fields) >= 2 and fields[-1].lstrip("*") == archive_name and re.fullmatch(r"[0-9a-fA-F]{64}", fields[0]):
            return fields[0].lower()
    # Deno's Windows releases ship a PowerShell Get-FileHash listing instead.
    ps: dict[str, str] = {}
    for raw_line in lines:
        key, sep, value = raw_line.partition(":")
        if sep and key.strip().lower() in {"algorithm", "hash", "path"}:
            ps[key.strip().lower()] = value.strip()
    digest = ps.get("hash", "").lower()
    if ps.get("algorithm", "").upper() == "SHA256" and re.fullmatch(r"[0-9a-f]{64}", digest) and PureWindowsPath(ps.get("path", "")).name == archive_name:
        return digest
    raise YouTubeSourceError("No SHA-256 checksum for the Deno archive")


def _safe_extract_deno(archive: bytes, destination: Path) -> None:
    """Extract only deno.exe, refusing Zip Slip paths."""
    destination.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination, prefix="deno-extract-") as temp_dir:
        archive_path = Path(temp_dir) / "runtime.zip"
        archive_path.write_bytes(archive)
        staged = Path(temp_dir) / "deno.exe"
        try:
            with zipfile.ZipFile(archive_path) as contents:
                selected = None
                for item in contents.infolist():
                    name = PurePosixPath(item.filename)
                    if name.is_absolute() or ".." in name.parts or "\\" in item.filename:
                        raise YouTubeSourceError("Deno archive contains an unsafe path")
                    if name.name.lower() == "deno.exe" and not item.is_dir():
                        if selected is not None:
                            raise YouTubeSourceError("Deno archive contains several executables")
                        selected = item
                if selected is None:
                    raise YouTubeSourceError("Deno archive has no deno.exe")
                with contents.open(selected) as source, staged.open("wb") as target:
                    shutil.copyfileobj(source, target)
        except zipfile.BadZipFile as error:
            raise YouTubeSourceError("Downloaded Deno archive is not a valid zip") from error
        staged.replace(destination / "deno.exe")


def install_deno_runtime(runtime_dir: Path, *, fetch_bytes: FetchBytes = _fetch_bytes) -> Path:
    """Install the pinned, checksum-verified deno.exe under the data dir (never on PATH)."""
    executable = runtime_dir / "deno.exe"
    marker = runtime_dir / "deno-version.txt"
    if executable.is_file() and marker.is_file() and marker.read_text(encoding="utf-8").strip() == DENO_VERSION:
        return executable
    try:
        expected = _checksum_from_manifest(fetch_bytes(DENO_CHECKSUM_URL), DENO_ARCHIVE_NAME)
        archive = fetch_bytes(DENO_ARCHIVE_URL)
    except YouTubeSourceError:
        raise
    except Exception as error:
        raise YouTubeSourceError(f"Could not download the Deno runtime: {error}") from error
    if hashlib.sha256(archive).hexdigest() != expected:
        raise YouTubeSourceError("Deno runtime failed its SHA-256 check")
    _safe_extract_deno(archive, runtime_dir)
    partial = marker.with_suffix(".part")
    partial.write_text(f"{DENO_VERSION}\n", encoding="utf-8")
    partial.replace(marker)
    return executable


def _load_cached(video_dir: Path) -> YouTubeSourceResult | None:
    try:
        metadata = json.loads((video_dir / "metadata.json").read_text(encoding="utf-8"))
        name = metadata["audio_filename"]
        if not isinstance(name, str) or Path(name).name != name:
            return None
        audio = video_dir / name
        if not audio.is_file() or audio.stat().st_size == 0:
            return None
        duration = metadata.get("duration_seconds")
        return YouTubeSourceResult(str(metadata["video_id"]), str(metadata["title"]), audio,
                                   float(duration) if isinstance(duration, (int, float)) else None, reused=True)
    except (KeyError, OSError, TypeError, ValueError, json.JSONDecodeError):
        return None


def _write_metadata(video_dir: Path, result: YouTubeSourceResult) -> None:
    data = {"video_id": result.video_id, "title": result.title, "duration_seconds": result.duration_seconds,
            "audio_filename": result.audio_path.name}
    partial = video_dir / "metadata.part"
    partial.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")
    partial.replace(video_dir / "metadata.json")


def _find_downloaded_audio(video_dir: Path, info: Mapping[str, Any]) -> Path | None:
    for item in info.get("requested_downloads") or []:
        if isinstance(item, Mapping) and isinstance(item.get("filepath"), str):
            candidate = Path(item["filepath"])
            if candidate.is_file() and candidate.stat().st_size:
                return candidate
    candidates = [c for c in video_dir.glob("source.*")
                  if c.is_file() and c.suffix not in {".part", ".ytdl"} and c.stat().st_size]
    return candidates[0] if len(candidates) == 1 else None


def _reject_live(info: Mapping[str, Any], _incomplete: bool = False) -> str | None:
    if info.get("is_live") or str(info.get("live_status") or "").lower() in {"is_live", "is_upcoming", "post_live"}:
        return "live or upcoming stream"
    return None


class _SilentLogger:
    """yt-dlp still prints ERROR lines for skipped search results under quiet; failures reach us as exceptions."""

    def debug(self, _msg: str) -> None: ...
    info = warning = error = debug


def _base_options(deno_path: Path) -> dict[str, Any]:
    return {
        "js_runtimes": {"deno": {"path": str(deno_path)}},
        "noplaylist": True,
        "quiet": True,
        "no_warnings": True,
        "noprogress": True,
        "logger": _SilentLogger(),
    }


def _default_ydl_factory(options: dict[str, Any]) -> Any:
    return importlib.import_module("yt_dlp").YoutubeDL(options)


def _read_searches(path: Path) -> dict[str, str]:
    """Track key -> picked video id; a missing or broken file is an empty cache."""
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    return {k: v for k, v in data.items() if isinstance(v, str)} if isinstance(data, dict) else {}


def _write_searches(path: Path, searches: dict[str, str]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    partial = path.with_suffix(".part")
    partial.write_text(json.dumps(searches, ensure_ascii=False, indent=2), encoding="utf-8")
    partial.replace(path)


def fetch_official_audio(
    artist: str,
    title: str,
    duration: float,
    *,
    data_root: Path | None = None,
    ydl_factory: YdlFactory | None = None,
    runtime_installer: Callable[[Path], Path] = install_deno_runtime,
) -> YouTubeSourceResult:
    """Search YouTube, pick the official upload (see search.pick_official), download or reuse its audio."""
    root = data_dir(data_root)
    # Re-runs for the same track skip the YouTube search (the slow part) when its audio is still cached.
    searches_file = root / "searches.json"
    searches = _read_searches(searches_file)
    track_key = f"{artist} - {title} ({round(duration)} s)"
    if track_key in searches:
        cached = _load_cached(root / "media" / "youtube" / searches[track_key])
        if cached is not None:
            return cached
    factory = ydl_factory or _default_ydl_factory
    deno_path = runtime_installer(root / "runtime" / "deno" / DENO_VERSION)

    # Full (not flat) extraction: flat search results carry no description.
    # ignoreerrors turns videos that fail to extract into None entries instead of aborting the search.
    # The quoted phrase matters: a plain "<artist> <title>" search returns MVs, live cuts and
    # lyric videos, and usually no official audio within the first 10 results.
    query = f'ytsearch{SEARCH_RESULTS}:{artist} {title} "Provided to YouTube by"'
    try:
        with factory({**_base_options(deno_path), "ignoreerrors": True}) as ydl:
            found = ydl.extract_info(query, download=False)
    except Exception as error:
        raise YouTubeSourceError(f"YouTube search failed: {error}") from error
    picked = pick_official((found or {}).get("entries") or [], artist, duration, title)
    if picked is None:
        raise YouTubeSourceError(f"No official YouTube audio for \"{artist} - {title}\" within {MAX_DURATION_GAP:g} s of {duration:g} s")

    video_id = str(picked["id"])
    video_dir = root / "media" / "youtube" / video_id
    _write_searches(searches_file, {**searches, track_key: video_id})
    cached = _load_cached(video_dir)
    if cached is not None:
        return cached

    video_dir.mkdir(parents=True, exist_ok=True)
    options = {**_base_options(deno_path), "format": "bestaudio/best",
               "outtmpl": str(video_dir / "source.%(ext)s"), "match_filter": _reject_live}
    try:
        with factory(options) as ydl:
            info = ydl.extract_info(f"https://www.youtube.com/watch?v={video_id}", download=True)
    except Exception as error:
        raise YouTubeSourceError(f"YouTube download failed: {error}") from error
    audio = _find_downloaded_audio(video_dir, info) if isinstance(info, Mapping) else None
    if audio is None:
        raise YouTubeSourceError(f"YouTube download of {video_id} left no audio file")
    raw_duration = info.get("duration")
    result = YouTubeSourceResult(video_id, str(info.get("title") or video_id), audio,
                                 float(raw_duration) if isinstance(raw_duration, (int, float)) else None, reused=False)
    _write_metadata(video_dir, result)
    return result
