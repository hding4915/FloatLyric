"""Plain Lyrics in, LRC out: the text-only steps of the Lyric Extractor."""
from __future__ import annotations

import re
from collections.abc import Iterable, Sequence

GAP_SECONDS = 3.0

_SECTION_WORDS = (
    r"verse|chorus|pre-?chorus|post-?chorus|bridge|intro|outro|hook|refrain|interlude|instrumental|"
    r"solo|break|drop|inst\.?|間奏|前奏|尾奏|副歌|主歌|サビ|Aメロ|Bメロ|Cメロ"
)
# [..] and 【..】 never hold sung words; (..) only when it names a section, since lyrics use parentheses too.
_LABEL = re.compile(rf"^(?:\[.*\]|【.*】|[(（]\s*(?:{_SECTION_WORDS})\s*\d*\s*:?\s*[)）])$", re.IGNORECASE)
_KANA = re.compile(r"[\u3040-\u30ff\uff66-\uff9d]")
_HAN = re.compile(r"[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]")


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


def detect_language(lines: Iterable[str]) -> str:
    text = "".join(lines)
    return "ja" if _KANA.search(text) else "zh" if _HAN.search(text) else "en"


def _stamp(seconds: float) -> str:
    cs = round(seconds * 100)
    return f"[{cs // 6000:02d}:{cs % 6000 // 100:02d}.{cs % 100:02d}]"


def format_lrc(lines: Sequence[tuple[float, float, str]], track_end: float) -> str:
    """`[mm:ss.xx]text` per (start, end, text) line, plus an empty timed line at a line's end
    when the next line (or the track's end) is more than 3 s away, so the Lyric Bar clears."""
    out = []
    for i, (start, end, text) in enumerate(lines):
        out.append(f"{_stamp(start)}{text}")
        next_start = lines[i + 1][0] if i + 1 < len(lines) else track_end
        if next_start - end > GAP_SECONDS:
            out.append(_stamp(end))
    return "".join(f"{line}\n" for line in out)
