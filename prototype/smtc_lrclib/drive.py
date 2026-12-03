# /// script
# requires-python = ">=3.10"
# dependencies = [
#   "winrt-runtime",
#   "winrt-Windows.Foundation",
#   "winrt-Windows.Foundation.Collections",
#   "winrt-Windows.Media.Control",
# ]
# ///
"""PROTOTYPE (throwaway, issue #2): drives Spotify through SMTC (same as media keys)
while smtc_probe.py watches. Plays whatever is in Spotify's current queue, shuffled.

Run alongside:  uv run smtc_probe.py 900   and   uv run drive.py
"""
import asyncio, datetime as dt, sys
from winrt.windows.media.control import GlobalSystemMediaTransportControlsSessionManager as M

SKIPS, DWELL = 24, 12  # tracks to sample, seconds on each


def ticks(s):  # SMTC positions are in 100 ns ticks
    return int(s * 10_000_000)


async def main():
    s = next(x for x in (await M.request_async()).get_sessions() if "spotify" in x.source_app_user_model_id.lower())
    say = lambda m: print(f"{dt.datetime.now():%H:%M:%S} {m}", flush=True)
    await s.try_change_shuffle_active_async(True)
    await s.try_play_async(); say("play")
    for i in range(SKIPS):
        await asyncio.sleep(DWELL)
        if i == 2:
            await s.try_change_playback_position_async(ticks(60)); say("seek -> 60s"); await asyncio.sleep(8)
        if i == 4:
            await s.try_pause_async(); say("pause"); await asyncio.sleep(5)
            await s.try_play_async(); say("resume"); await asyncio.sleep(8)
        if i == 6:
            await s.try_change_playback_position_async(ticks(5)); say("seek back -> 5s"); await asyncio.sleep(8)
        await s.try_skip_next_async(); say(f"skip {i + 1}/{SKIPS}")
    await asyncio.sleep(3)
    tl = s.get_timeline_properties()
    left = (tl.end_time - tl.position).total_seconds()
    say(f"letting this track play through untouched ({left:.0f}s)")
    await asyncio.sleep(left + 5)
    await s.try_pause_async(); say("pause, done")


asyncio.run(main())
