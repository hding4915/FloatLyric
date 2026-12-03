# /// script
# requires-python = ">=3.10"
# ///
"""PROTOTYPE (throwaway, issue #2): LRCLIB hit rate for the user's real songs.

Run:  uv run prototype/smtc_lrclib/lrclib_probe.py
Reads songs.jsonl (written by smtc_probe.py). Match rule: title + artist, duration within 2 s.
On a miss, retries with a cleaned title (no brackets, feat., "- Remastered" etc.).
"""
import json, re, sys, time, urllib.parse, urllib.request
from collections import Counter
from pathlib import Path

HERE = Path(__file__).parent
UA = "FloatLyric-prototype (https://github.com/)"  # generic client name; LRCLIB asks for one


def search(title, artist=None):
    # artist=None: free-text title search; SMTC's artist often differs from LRCLIB's (e.g. "Wuthering Waves" vs "鳴潮先約電臺")
    q = urllib.parse.urlencode({"track_name": title, "artist_name": artist} if artist else {"q": title})
    req = urllib.request.Request(f"https://lrclib.net/api/search?{q}", headers={"User-Agent": UA})
    with urllib.request.urlopen(req, timeout=15) as r:
        return json.load(r)


def classify(results, duration):
    near = [r for r in results if r.get("duration") and abs(r["duration"] - duration) <= 2]
    if any(r.get("syncedLyrics") for r in near):
        return "synced"
    if any(r.get("plainLyrics") for r in near):
        return "plain"
    return "none"


def clean(title):
    t = re.sub(r"\s*[\(\[（【].*?[\)\]）】]", "", title)  # (feat. x), [Live], （中文）
    t = re.sub(r"\s+-\s+.*$", "", t)  # " - Remastered 2011", " - From 'Movie'"
    return t.strip()


def lang(s):
    if re.search(r"[぀-ヿ]", s):
        return "ja"
    if re.search(r"[가-힯]", s):
        return "ko"
    if re.search(r"[一-鿿]", s):
        return "zh"  # shortcut: kanji-only Japanese titles land here; fix by hand in the table
    return "en"


def main():
    songs = [json.loads(l) for l in (HERE / "songs.jsonl").open(encoding="utf-8")]
    rows, tally, cleaned_hits, title_only_hits = [], Counter(), 0, 0
    for s in songs:
        res = classify(search(s["title"], s["artist"]), s["duration_s"])
        via_clean = False
        if res == "none" and clean(s["title"]) != s["title"]:
            res = classify(search(clean(s["title"]), s["artist"]), s["duration_s"])
            via_clean = res != "none"
            cleaned_hits += via_clean
        via_title_only = False
        if res == "none":  # shortcut: title+duration only can false-match generic titles; check the table by eye
            for t in dict.fromkeys([s["title"], clean(s["title"])]):
                res = classify(search(t), s["duration_s"])
                if res != "none":
                    via_title_only = True
                    break
            title_only_hits += via_title_only
        lg = lang(s["title"] + s["artist"])
        tally[(lg, res)] += 1
        rows.append({**s, "lang": lg, "result": res, "via_clean_title": via_clean, "via_title_only": via_title_only})
        tag = "(cleaned) " if via_clean else "(title-only) " if via_title_only else ""
        print(f"{res:6} {lg} {tag}{s['title']} - {s['artist']} [{s['duration_s']}s]")
        time.sleep(0.3)  # be polite to a free service
    (HERE / "lrclib_results.json").write_text(json.dumps(rows, ensure_ascii=False, indent=1), encoding="utf-8")

    print(f"\n=== LRCLIB summary ({len(songs)} songs) ===")
    print(f"{'lang':5} {'synced':>7} {'plain':>6} {'none':>5} {'total':>6}")
    for lg in ("zh", "ja", "ko", "en", "all"):
        c = {r: sum(v for (l, rr), v in tally.items() if rr == r and (lg == "all" or l == lg)) for r in ("synced", "plain", "none")}
        n = sum(c.values())
        if n:
            print(f"{lg:5} {c['synced']:7} {c['plain']:6} {c['none']:5} {n:6}   synced rate {c['synced']/n:.0%}")
    print("hits only after cleaning the title:", cleaned_hits)
    print("hits only when ignoring the artist (title + duration):", title_only_hits)


assert clean("Yesterday - Remastered 2009") == "Yesterday"
assert clean("紅蓮華 (TV Size)") == "紅蓮華"
assert classify([{"duration": 200, "syncedLyrics": "[00:01]x"}], 201.5) == "synced"
assert classify([{"duration": 200, "syncedLyrics": "[00:01]x"}], 203) == "none"
assert lang("夜に駆ける") == "ja" and lang("晴天") == "zh" and lang("Hello") == "en"

if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
