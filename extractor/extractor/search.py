"""Find the track's official YouTube audio among yt-dlp search results."""
from __future__ import annotations

import re
from collections.abc import Iterable, Mapping
from typing import Any

MAX_DURATION_GAP = 2.0

_INSTRUMENTAL_RE = re.compile(
    r"\b(?:instrumental|off[\s-]*vocal|karaoke|backing\s+track|minus\s+one|inst)\b|伴奏|純音樂|纯音乐|カラオケ",
    re.IGNORECASE,
)
_VARIANT_RE = re.compile(
    r"\b(?:alternate|alt\s+version|remix|live|acoustic|demo|sped\s+up|slowed|nightcore|cover)\b",
    re.IGNORECASE,
)


def _norm(text: str) -> str:
    return re.sub(r"[\W_]+", "", text.casefold())


def is_official(entry: Mapping[str, Any], artist: str) -> bool:
    description = str(entry.get("description") or "").lstrip()
    channel = str(entry.get("channel") or entry.get("uploader") or "")
    return description.startswith("Provided to YouTube by") or channel.casefold() == f"{artist} - Topic".casefold()


def _is_rejected_instrumental(entry_title: str, requested_title: str) -> bool:
    return bool(_INSTRUMENTAL_RE.search(entry_title)) and not bool(_INSTRUMENTAL_RE.search(requested_title))


def _is_unwanted_variant(entry_title: str, requested_title: str) -> bool:
    return bool(_VARIANT_RE.search(entry_title)) and not bool(_VARIANT_RE.search(requested_title))


def _matches_title(entry_title: str, requested_title: str) -> bool:
    req = _norm(requested_title)
    cand = _norm(entry_title)
    if not req or not cand:
        return True
    return req in cand or cand in req


def _matches_artist(entry: Mapping[str, Any], artist: str) -> bool:
    req = _norm(artist)
    if not req:
        return True
    blob = _norm(f"{entry.get('channel') or ''} {entry.get('uploader') or ''} {entry.get('description') or ''} {entry.get('title') or ''}")
    return req in blob


def pick_official(
    entries: Iterable[Mapping[str, Any] | None],
    artist: str,
    duration: float,
    title: str = "",
) -> Mapping[str, Any] | None:
    """The official upload matching `artist`/`title` and closest to `duration` within 2 s; None if there is none."""
    matches = [
        e for e in entries
        if e and isinstance(e.get("duration"), (int, float))
        and abs(e["duration"] - duration) <= MAX_DURATION_GAP
        and is_official(e, artist)
        and not _is_rejected_instrumental(str(e.get("title") or ""), title)
    ]
    return min(
        matches,
        key=lambda e: (
            _is_unwanted_variant(str(e.get("title") or ""), title),
            bool(title) and not _matches_title(str(e.get("title") or ""), title),
            bool(title) and not _matches_artist(e, artist),
            abs(e["duration"] - duration),
        ),
        default=None,
    )
