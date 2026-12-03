# PROTOTYPE: SMTC position accuracy + LRCLIB hit rate (issue #2)

Throwaway. Lives only on branch `prototype/smtc-lrclib`, never merged to main.

1. `uv run prototype/smtc_lrclib/smtc_probe.py`. Play Spotify and get through 20+ songs (mix of zh/ja/en; skipping after a few seconds is fine). Seek, pause, resume and skip a few times, and let at least one song play through untouched. Ctrl+C prints the cadence and drift summary. Tracks go to `songs.jsonl`, events to `smtc_log.jsonl`.
2. `uv run prototype/smtc_lrclib/lrclib_probe.py` prints the LRCLIB synced/plain/none table by language and writes `lrclib_results.json`.

Commit the result files to this branch and paste both summaries into issue #2.
