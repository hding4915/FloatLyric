"""Find the track's official YouTube audio among yt-dlp search results."""
from __future__ import annotations

from collections.abc import Iterable, Mapping
from typing import Any

MAX_DURATION_GAP = 2.0


def is_official(entry: Mapping[str, Any], artist: str) -> bool:
    description = str(entry.get("description") or "").lstrip()
    channel = str(entry.get("channel") or entry.get("uploader") or "")
    return description.startswith("Provided to YouTube by") or channel.casefold() == f"{artist} - Topic".casefold()


def pick_official(entries: Iterable[Mapping[str, Any] | None], artist: str, duration: float) -> Mapping[str, Any] | None:
    """The official upload whose duration is closest to `duration`, within 2 s; None if there is none."""
    matches = [
        e for e in entries
        if e and isinstance(e.get("duration"), (int, float))
        and abs(e["duration"] - duration) <= MAX_DURATION_GAP and is_official(e, artist)
    ]
    return min(matches, key=lambda e: abs(e["duration"] - duration), default=None)
