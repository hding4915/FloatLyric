import json
import tempfile
import unittest
from pathlib import Path

from eval import (
    _pick_duration,
    aggregate_errors,
    cached_vocals,
    evaluate_file,
    format_report,
    parse_lrc,
    parse_word_lrc,
    score_ends,
    score_times,
    score_words,
)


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

    def test_parse_word_lrc_extracts_words_drops_end_tags_and_strips_for_parse_lrc(self):
        lrc = (
            "[offset:+500]\n"
            "[00:10.00]<00:10.00>Hello <00:10.50>world<00:11.00>\n"
            "[00:12.00]Plain line\n"
        )
        parsed = parse_word_lrc(lrc)
        self.assertEqual(
            parsed,
            [
                (9.5, "Hello world", ((9.5, "Hello "), (10.0, "world"))),
                (11.5, "Plain line", ()),
            ],
        )
        self.assertEqual(parse_lrc(lrc), [(9.5, "Hello world"), (11.5, "Plain line")])


class ScoreWordsTests(unittest.TestCase):
    def test_matches_by_line_and_position_across_punctuation_splits_and_dropped_lines(self):
        ref = [
            # Reference splits trailing `?` into its own tag; extractor keeps `head?` together.
            ((10.0, "My "), (10.5, "head"), (10.9, "?")),
            # Line 2 is dropped by extractor (untrusted) — counted in total_ref, skipped in scoring.
            ((20.0, "Drop "), (20.4, "me")),
            # Line 3 has a +1.0s constant offset plus small jitter.
            ((30.0, "你"), (30.5, "好")),
        ]
        pred = [
            ((11.0, "My "), (11.7, "head?")),
            (),
            ((31.0, "你"), (31.3, "好")),
        ]
        wm, total_ref = score_words(ref, pred)
        self.assertEqual(total_ref, 6)  # `?` is punctuation-only, not counted
        self.assertIsNotNone(wm)
        assert wm is not None
        self.assertEqual(wm.lines, 4)
        self.assertAlmostEqual(wm.best_offset, 1.0)
        self.assertAlmostEqual(wm.shifted_median_abs, 0.1)
        self.assertAlmostEqual(wm.shifted_within_half, 1.0)

    def test_all_dropped_returns_none_and_line_mismatch_raises(self):
        wm, total_ref = score_words([((1.0, "Hi"),)], [()])
        self.assertIsNone(wm)
        self.assertEqual(total_ref, 1)
        with self.assertRaises(ValueError):
            score_words([((1.0, "Hi"),)], [])

    def test_score_ends_preserves_systematic_end_bias_using_word_offset(self):
        # Audio has +1.0s global offset, while predicted ends are 0.6s early relative to word starts.
        em = score_ends([10.0, 20.0, 30.0], [10.4, None, 30.4], offset=1.0)
        self.assertIsNotNone(em)
        assert em is not None
        self.assertEqual(em.lines, 2)
        self.assertAlmostEqual(em.shifted_median_abs, 0.6)
        self.assertAlmostEqual(em.shifted_within_half, 0.0)
        self.assertAlmostEqual(em.within(0.2), 0.0)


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
            self.assertNotIn("Word shifted", report)

    def test_evaluate_file_scores_word_timing_when_reference_has_word_tags(self):
        with tempfile.TemporaryDirectory() as tmp:
            lrc = Path(tmp) / "Bon Jovi - Wanted Dead Or Alive.lrc"
            lrc.write_text(
                "[00:48.00]<00:48.00>It's <00:48.50>all <00:49.00>the <00:49.50>same<00:50.00>\n"
                "[00:51.50]<00:51.50>Only <00:52.00>names<00:52.50>\n",
                encoding="utf-8",
            )

            def fake_run(_a: str, _t: str, _d: int, _plain: Path, out: Path) -> None:
                out.write_text(
                    "[00:49.00]<00:49.00>It's <00:49.60>all <00:49.90>the <00:50.50>same<00:51.00>\n"
                    "[00:52.50]Only names\n",
                    encoding="utf-8",
                )

            result = evaluate_file(lrc, lookup_duration=lambda _a, _t, _n, _m: 308, run_extractor=fake_run)
            self.assertEqual(result.word_total, 6)
            self.assertIsNotNone(result.word_metrics)
            assert result.word_metrics is not None
            self.assertEqual(result.word_metrics.lines, 4)
            self.assertAlmostEqual(result.word_metrics.within(0.2), 1.0)
            self.assertAlmostEqual(result.word_metrics.shifted_within_half, 1.0)
            self.assertIsNotNone(result.end_metrics)
            assert result.end_metrics is not None
            self.assertEqual(result.end_metrics.lines, 1)
            self.assertAlmostEqual(result.end_metrics.shifted_within_half, 1.0)
            report = format_report([result])
            self.assertIn("Word offset", report)
            self.assertIn("Word shifted ≤0.2s", report)
            self.assertIn("Word shifted ≤0.3s", report)
            self.assertIn("Word shifted ≤0.5s", report)
            self.assertIn("End shifted ≤0.5s", report)
            self.assertIn("4/6 (67%)", report)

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


if __name__ == "__main__":
    unittest.main()
