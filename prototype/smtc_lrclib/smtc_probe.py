# /// script
# requires-python = ">=3.10"
# dependencies = [
#   "winrt-runtime",
#   "winrt-Windows.Foundation",
#   "winrt-Windows.Foundation.Collections",
#   "winrt-Windows.Media.Control",
# ]
# ///
"""PROTOTYPE (throwaway, issue #2): how often does Spotify report position via SMTC,
and how far does local interpolation drift between reports?

Run:  uv run prototype/smtc_lrclib/smtc_probe.py
Play Spotify, seek / pause / resume / skip a few times, then Ctrl+C for the summary.
Every track seen is appended to songs.jsonl, which lrclib_probe.py reads.
"""
import asyncio, datetime as dt, json, statistics, sys, time
from pathlib import Path
from winrt.windows.media.control import (
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
)

HERE = Path(__file__).parent
SONGS = HERE / "songs.jsonl"
LOG = HERE / "smtc_log.jsonl"
JUMP_S = 3.0  # a report further than this from the prediction is a seek/skip, not drift

gaps, drifts, jumps, receipt_drifts = [], [], [], []


def now_utc():
    return dt.datetime.now(dt.timezone.utc)


def log(**kw):
    with LOG.open("a", encoding="utf-8") as f:
        f.write(json.dumps(kw, ensure_ascii=False, default=str) + "\n")


def summary():
    print("\n\n=== SMTC summary ===")
    def s(xs, unit="s"):
        if not xs:
            return "n/a"
        a = sorted(abs(x) for x in xs)
        return f"n={len(a)} median={statistics.median(a):.3f}{unit} p95={a[int(len(a)*.95)-1 if len(a)>1 else 0]:.3f}{unit} max={a[-1]:.3f}{unit}"
    print("gap between position reports while playing:", s(gaps))
    print("interpolation drift at next report (by SMTC LastUpdatedTime):", s(drifts))
    print("interpolation drift at next report (by local receipt time):  ", s(receipt_drifts))
    print(f"jumps (|err| > {JUMP_S}s, i.e. seek/skip/resume):", len(jumps), [round(j, 1) for j in jumps[:20]])
    log(kind="summary", gaps=gaps, drifts=drifts, receipt_drifts=receipt_drifts, jumps=jumps)


async def main():
    mgr = await Manager.request_async()
    seen_tracks = {json.loads(l)["key"] for l in SONGS.open(encoding="utf-8")} if SONGS.exists() else set()
    prev = None  # (track_key, position_s, last_updated, receipt_mono, playing)
    track, last_meta = None, 0.0
    print("waiting for Spotify... (Ctrl+C to stop)")
    while True:
        await asyncio.sleep(0.05)
        if (HERE / "STOP").exists():  # drive.py run finished
            return
        sess = next((x for x in mgr.get_sessions() if "spotify" in x.source_app_user_model_id.lower()), None)
        if not sess:
            print("\rno Spotify SMTC session" + " " * 60, end="")
            continue
        tl = sess.get_timeline_properties()
        playing = sess.get_playback_info().playback_status == Status.PLAYING
        if time.monotonic() - last_meta > 0.5:
            last_meta = time.monotonic()
            p = await sess.try_get_media_properties_async()
            dur = (tl.end_time - tl.start_time).total_seconds()
            track = {"key": f"{p.title}\x1f{p.artist}", "title": p.title, "artist": p.artist,
                     "album": p.album_title, "duration_s": round(dur, 1)}
            if track["key"] not in seen_tracks and p.title:
                seen_tracks.add(track["key"])
                with SONGS.open("a", encoding="utf-8") as f:
                    f.write(json.dumps(track, ensure_ascii=False) + "\n")
        if not track:
            continue
        pos = tl.position.total_seconds()
        upd = tl.last_updated_time
        mono = time.monotonic()
        cur = (track["key"], pos, upd, mono, playing)
        if prev is None or (upd, pos, playing, track["key"]) != (prev[2], prev[1], prev[4], prev[0]):
            # a new report from SMTC
            ev = dict(kind="report", t=now_utc(), title=track["title"], pos=pos, updated=upd, playing=playing)
            if prev and prev[0] == track["key"] and prev[4] and playing:
                gap = (upd - prev[2]).total_seconds()
                err = pos - (prev[1] + gap)
                rerr = pos - (prev[1] + (mono - prev[3]))
                ev.update(gap=gap, err=err, receipt_err=rerr)
                if abs(err) > JUMP_S:
                    jumps.append(err)
                else:
                    gaps.append(gap); drifts.append(err); receipt_drifts.append(rerr)
            log(**ev)
            print(f"\n[report] pos={pos:7.2f}s playing={playing} updated={upd:%H:%M:%S.%f}"
                  + (f" gap={ev['gap']:.2f}s err={ev['err']:+.3f}s rcpt_err={ev['receipt_err']:+.3f}s" if "gap" in ev else ""))
            prev = cur
        interp = pos + ((now_utc() - upd).total_seconds() if playing else 0)
        print(f"\r{track['title'][:30]} - {track['artist'][:20]} | dur {track['duration_s']:.0f}s | "
              f"reported {pos:6.1f}s | interpolated {interp:6.2f}s | {'PLAY ' if playing else 'PAUSE'}   ", end="")


async def run():
    # optional argv[1]: stop after N seconds (for unattended runs driven by drive.py)
    try:
        await asyncio.wait_for(main(), float(sys.argv[1]) if len(sys.argv) > 1 else None)
    except asyncio.TimeoutError:
        pass


try:
    asyncio.run(run())
    summary()
except KeyboardInterrupt:
    summary()
    sys.exit(0)
