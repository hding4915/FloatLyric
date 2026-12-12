"""Plain Lyrics in, LRC out: the text-only steps of the Lyric Extractor."""
from __future__ import annotations

import re
from collections.abc import Iterable, Sequence
from dataclasses import dataclass

GAP_SECONDS = 3.0


@dataclass(frozen=True)
class TimedLine:
    start: float
    end: float
    text: str
    words: tuple[tuple[float, str], ...] = ()

_SECTION_WORDS = (
    r"verse|chorus|pre-?chorus|post-?chorus|bridge|intro|outro|hook|refrain|interlude|instrumental|"
    r"solo|break|drop|inst\.?|間奏|前奏|尾奏|副歌|主歌|サビ|Aメロ|Bメロ|Cメロ"
)
# [..] and 【..】 never hold sung words; (..) only when it names a section, since lyrics use parentheses too.
_LABEL = re.compile(rf"^(?:\[.*\]|【.*】|[(（]\s*(?:{_SECTION_WORDS})\s*\d*\s*:?\s*[)）])$", re.IGNORECASE)
_KANA = re.compile(r"[\u3040-\u30ff\uff66-\uff9d]")
_HAN = re.compile(r"[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]")
_TIME_TAG = re.compile(r"\[(\d+):(\d+(?:\.\d+)?)\]")
_WORD_TAG = re.compile(r"<(\d+):(\d+(?:\.\d+)?)>")
_OFFSET_TAG = re.compile(r"^\[offset:\s*([+-]?\d+)\s*\]$", re.IGNORECASE)


# Genius pastes "You might also like" and up to 3 recommended songs (a title and an artists line each) mid-lyrics.
_RECOMMENDATIONS = "you might also like"
_RECOMMENDATION_LINES = 6


def clean_lines(text: str) -> list[str]:
    """The lines to align: no blanks, no section labels, nothing without a letter or digit, no Genius
    recommendations. Repeats stay."""
    out, skip = [], 0
    for line in text.replace("\ufeff", "").splitlines():
        line = line.strip()
        if line.lower() == _RECOMMENDATIONS:
            skip = _RECOMMENDATION_LINES
        elif _LABEL.match(line):
            skip = 0  # the recommendations end at the next section label, or after 3 songs
        elif skip and line:
            skip -= 1
        elif line and any(c.isalnum() for c in line):
            out.append(line)
    return out


def parse_anchored_lines(text: str) -> tuple[list[str], list[float] | None]:
    """Parse timed LRC into `(lines, anchor_starts)` when `[mm:ss.xx]` tags are present; else `(clean_lines, None)`."""
    offset_s = 0.0
    entries: list[tuple[float, str]] = []
    for raw in text.replace("\ufeff", "").splitlines():
        line = raw.strip()
        if offset_match := _OFFSET_TAG.match(line):
            offset_s = int(offset_match.group(1)) / 1000.0
            continue
        times: list[float] = []
        pos = 0
        while match := _TIME_TAG.match(line, pos):
            times.append(int(match.group(1)) * 60 + float(match.group(2)))
            pos = match.end()
        if not times:
            continue
        plain = _WORD_TAG.sub("", line[pos:])
        cleaned = clean_lines(plain)
        if not cleaned:
            continue
        for t in times:
            entries.append((t, cleaned[0]))
    if not entries:
        return clean_lines(text), None
    entries.sort(key=lambda item: item[0])
    return [body for _, body in entries], [max(0.0, t - offset_s) for t, _ in entries]


def detect_language(lines: Iterable[str]) -> str:
    text = "".join(lines)
    return "ja" if _KANA.search(text) else "zh" if _HAN.search(text) else "en"


def _stamp(seconds: float) -> str:
    cs = round(seconds * 100)
    return f"[{cs // 6000:02d}:{cs % 6000 // 100:02d}.{cs % 100:02d}]"


def _word_stamp(seconds: float) -> str:
    cs = round(seconds * 100)
    return f"<{cs // 6000:02d}:{cs % 6000 // 100:02d}.{cs % 100:02d}>"


def _unpack_line(item: TimedLine | tuple[float, float, str]) -> tuple[float, float, str, tuple[tuple[float, str], ...]]:
    if isinstance(item, TimedLine):
        return item.start, item.end, item.text, item.words
    start, end, text = item
    return start, end, text, ()


def format_lrc(lines: Sequence[TimedLine | tuple[float, float, str]], track_end: float) -> str:
    """`[mm:ss.xx]text` (or enhanced LRC `<mm:ss.xx>` word tags + end tag when a line has Word Timing)
    per line, plus an empty timed line at a line's end when the next line (or the track's end) is
    more than 3 s away, so the Lyric Bar clears."""
    unpacked = [_unpack_line(item) for item in lines]
    out = []
    for i, (start, end, text, words) in enumerate(unpacked):
        if words:
            clamped = []
            prev = start
            for t, word in words:
                t = max(prev, min(end, t))
                clamped.append(f"{_word_stamp(t)}{word}")
                prev = t
            body = "".join(clamped) + _word_stamp(max(prev, end))
        else:
            body = text
        out.append(f"{_stamp(start)}{body}")
        next_start = unpacked[i + 1][0] if i + 1 < len(unpacked) else track_end
        if next_start - end > GAP_SECONDS:
            out.append(_stamp(end))
    return "".join(f"{line}\n" for line in out)
