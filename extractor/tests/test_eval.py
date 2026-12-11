import json
import tempfile
import unittest
from pathlib import Path

from types import SimpleNamespace
from unittest.mock import patch

from eval import (_pick_duration, aggregate_errors, cached_vocals, evaluate_file, find_audio, format_report, parse_lrc,
                  run_extractor_cli, score_times)


class ParseLrcTests(unittest.TestCase):
    def test_parses_timed_lines_drops_interludes_and_labels(self):
        lrc = (
            "[ar:Artist]\n"
            "[00:01.50][Chorus]\n"
            "[00:10.25]Hello world\n"
            "[00:13.00]\n"
            "[01:02.500]Second line\n"
            "[01:05.00]♪ ♪\n"
        )
        self.assertEqual(parse_lrc(lrc), [(10.25, "Hello world"), (62.5, "Second line")])

    def test_expands_multi_timestamp_lines_in_time_order_and_applies_offset(self):
        lrc = "[offset:+500]\n[00:02.00][00:10.00]Chorus\n[00:05.00]Verse\n"
        # +500ms offset shows lines 0.5s sooner, matching FloatLyric's lrc.rs.
        self.assertEqual(parse_lrc(lrc), [(1.5, "Chorus"), (4.5, "Verse"), (9.5, "Chorus")])


class ScoreTimesTests(unittest.TestCase):
    def test_raw_and_offset_removed_metrics(self):
        gt = [10.0, 20.0, 30.0, 40.0]
        pred = [12.0, 22.2, 31.8, 42.6]
        m = score_times(gt, pred)
        self.assertAlmostEqual(m.median_abs, 2.1)
        self.assertAlmostEqual(m.within_half, 0.0)
        self.assertAlmostEqual(m.best_offset, 2.1)
        self.assertAlmostEqual(m.shifted_median_abs, 0.2)
        self.assertAlmostEqual(m.shifted_within_half, 1.0)

    def test_mismatched_or_empty_raises(self):
        with self.assertRaises(ValueError):
            score_times([1.0, 2.0], [1.0])
        with self.assertRaises(ValueError):
            score_times([], [])

    def test_overall_pools_per_song_offset_removed_errors(self):
        # Song 1 is shifted +2.0s; song 2 is shifted -2.0s. Each song's own offset is removed before pooling.
        s1 = score_times([10.0, 20.0], [12.0, 22.0])
        s2 = score_times([10.0, 20.0], [8.0, 18.4])
        overall = aggregate_errors([s1, s2])
        self.assertAlmostEqual(overall.median_abs, 2.0)
        self.assertAlmostEqual(overall.within_half, 0.0)
        self.assertAlmostEqual(overall.shifted_median_abs, 0.1)
        self.assertAlmostEqual(overall.shifted_within_half, 1.0)


class EvaluateFileTests(unittest.TestCase):
    def test_strips_times_runs_extractor_and_scores_in_order(self):
        with tempfile.TemporaryDirectory() as tmp:
            lrc = Path(tmp) / "Bon Jovi - Wanted Dead Or Alive.lrc"
            lrc.write_text("[00:48.00]It's all the same\n[00:51.50]Only the names will change\n", encoding="utf-8")
            seen = {}

            def fake_run(artist: str, title: str, duration: int, plain: Path, out: Path) -> None:
                seen["args"] = (artist, title, duration)
                seen["plain"] = plain.read_text(encoding="utf-8")
                out.write_text(
                    "[00:49.00]It's all the same\n[00:52.70]Only the names will change\n[00:56.00]\n",
                    encoding="utf-8",
                )

            result = evaluate_file(lrc, lookup_duration=lambda _a, _t, _n, _m: 308, run_extractor=fake_run)
            self.assertEqual(seen["args"], ("Bon Jovi", "Wanted Dead Or Alive", 308))
            self.assertEqual(seen["plain"], "It's all the same\nOnly the names will change\n")
            self.assertEqual(result.language, "en")
            self.assertAlmostEqual(result.metrics.median_abs, 1.1)
            self.assertAlmostEqual(result.metrics.shifted_median_abs, 0.1)
            report = format_report([result])
            self.assertIn("Bon Jovi - Wanted Dead Or Alive", report)
            self.assertIn("Overall", report)

    def test_pick_duration_ignores_lrclib_hits_shorter_than_last_line(self):
        hits = [
            {"duration": 181.0, "syncedLyrics": "[00:01.00]a\n[03:39.00]b\n"},
            {"duration": 230.8, "syncedLyrics": "[00:01.00]a\n[03:39.00]b\n"},
        ]
        self.assertEqual(_pick_duration(hits, expected_lines=2, min_duration=219.0), 230)

    def test_cached_vocals_resolves_from_searches_json(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            vocals = root / "media" / "youtube" / "vid123" / "vocals.wav"
            vocals.parent.mkdir(parents=True)
            vocals.write_bytes(b"RIFF")
            (root / "searches.json").write_text(json.dumps({"Artist - Song (200 s)": "vid123"}), encoding="utf-8")
            self.assertEqual(cached_vocals("Artist - Song", data_root=root), vocals)
            with self.assertRaises(FileNotFoundError):
                cached_vocals("Artist - Missing", data_root=root)


class AudioDirTests(unittest.TestCase):
    def test_find_audio_matches_the_lrc_stem_with_any_audio_extension(self):
        with tempfile.TemporaryDirectory() as tmp:
            audio_dir = Path(tmp)
            (audio_dir / "Owl City - Good Time.lrc").write_text("", encoding="utf-8")
            song = audio_dir / "Owl City - Good Time.opus"
            song.write_bytes(b"audio")
            self.assertEqual(find_audio(audio_dir, "Owl City - Good Time"), song)
            with self.assertRaises(FileNotFoundError):
                find_audio(audio_dir, "Owl City - Fireflies")

    def test_audio_skips_the_lrclib_lookup_passes_audio_and_saves_the_prediction(self):
        with tempfile.TemporaryDirectory() as tmp:
            lrc = Path(tmp) / "Owl City - Good Time.lrc"
            lrc.write_text("[00:10.00]Woah-oh-oh-oh\n[00:15.00]It's always a good time\n", encoding="utf-8")
            audio = Path(tmp) / "Owl City - Good Time.m4a"
            seen = {}

            def fake_run(artist, title, duration, plain, out, *, audio=None):
                seen["args"] = (artist, title, duration, audio)
                out.write_text("[00:10.20]Woah-oh-oh-oh\n[00:15.10]It's always a good time\n", encoding="utf-8")

            def no_lookup(*_):
                raise AssertionError("looked up LRCLIB")

            out_dir = Path(tmp) / "pred"
            result = evaluate_file(lrc, lookup_duration=no_lookup, run_extractor=fake_run, audio=audio, out_dir=out_dir)
            self.assertEqual(seen["args"], ("Owl City", "Good Time", None, audio))
            self.assertAlmostEqual(result.metrics.median_abs, 0.15)
            self.assertIn("[00:10.20]", (out_dir / "Owl City - Good Time.lrc").read_text(encoding="utf-8"))

    def test_run_extractor_cli_passes_audio_and_omits_unknown_duration(self):
        calls = []
        with patch("eval.subprocess.run", side_effect=lambda cmd, **_: calls.append(cmd) or SimpleNamespace(returncode=0)):
            run_extractor_cli("A", "T", None, Path("p.txt"), Path("o.lrc"), audio=Path("a.flac"))
            run_extractor_cli("A", "T", 200, Path("p.txt"), Path("o.lrc"))
        self.assertEqual(calls[0][3:], ["--artist", "A", "--title", "T", "--audio", "a.flac", "p.txt", "-o", "o.lrc"])
        self.assertEqual(calls[1][3:], ["--artist", "A", "--title", "T", "--duration", "200", "p.txt", "-o", "o.lrc"])


if __name__ == "__main__":
    unittest.main()
