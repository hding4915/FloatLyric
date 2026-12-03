# /// script
# requires-python = ">=3.10"
# dependencies = ["winrt-runtime","winrt-Windows.Foundation","winrt-Windows.Foundation.Collections","winrt-Windows.Media.Control"]
# ///
"""PROTOTYPE (throwaway, issue #2): collect the user's recent songs for lrclib_probe.py.
Turns shuffle off, waits for the user to start Liked Songs (sorted Recently added) from #1,
then skips through N tracks in order, appending each to songs.jsonl.
Run: uv run collect.py 40
"""
import asyncio, json, sys
from pathlib import Path
from winrt.windows.media.control import (GlobalSystemMediaTransportControlsSessionManager as M,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status)

N = int(sys.argv[1]) if len(sys.argv) > 1 else 40
OUT = Path(__file__).parent / "songs.jsonl"


async def main():
    s = next(x for x in (await M.request_async()).get_sessions() if "spotify" in x.source_app_user_model_id.lower())
    await s.try_change_shuffle_active_async(False)
    print("shuffle off; waiting for you to press play on Liked Songs #1 ...", flush=True)
    while s.get_playback_info().playback_status != Status.PLAYING:
        await asyncio.sleep(0.5)
    await asyncio.sleep(2)
    seen = set()
    for i in range(N):
        p = await s.try_get_media_properties_async()
        tl = s.get_timeline_properties()
        key = f"{p.title}\x1f{p.artist}"
        if key not in seen:
            seen.add(key)
            row = {"key": key, "title": p.title, "artist": p.artist, "album": p.album_title,
                   "duration_s": round((tl.end_time - tl.start_time).total_seconds(), 1)}
            OUT.open("a", encoding="utf-8").write(json.dumps(row, ensure_ascii=False) + "\n")
            print(i + 1, p.title, "-", p.artist, flush=True)
        await s.try_skip_next_async()
        await asyncio.sleep(4)
    await s.try_pause_async()


asyncio.run(main())
