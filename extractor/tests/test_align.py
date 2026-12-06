import io
import sys
import unittest
from unittest.mock import patch

from extractor.__main__ import main, parse_args
from extractor.align import AlignmentError, line_start, list_models, missing_models, patch_failed_lines, resolve_device, unsure_runs
from extractor.ctc import fuse_whisper_ctc


class PatchFailedLinesTests(unittest.TestCase):
    def test_failed_line_takes_the_retry_time_other_lines_keep_theirs(self):
        # "Endlessly" came back with zero duration at the next line's start.
        first = [(60.0, 63.2, "a"), (72.2, 72.2, "Endlessly"), (72.2, 74.0, "Ah")]
        retry = [(60.1, 63.3, "a"), (63.7, 66.2, "Endlessly"), (66.7, 68.0, "Ah")]
        self.assertEqual(patch_failed_lines(first, retry), [(60.0, 63.2, "a"), (63.7, 66.2, "Endlessly"), (72.2, 74.0, "Ah")])

    def test_retry_time_out_of_order_is_not_used(self):
        first = [(10.0, 12.0, "a"), (20.0, 20.0, "b"), (20.0, 22.0, "c")]
        retry = [(10.0, 12.0, "a"), (25.0, 26.0, "b"), (20.0, 22.0, "c")]
        self.assertEqual(patch_failed_lines(first, retry), first)

    def test_retry_that_failed_too_is_not_used(self):
        first = [(10.0, 12.0, "a"), (20.0, 20.0, "b"), (20.0, 22.0, "c")]
        retry = [(10.0, 12.0, "a"), (15.0, 15.0, "b"), (20.0, 22.0, "c")]
        self.assertEqual(patch_failed_lines(first, retry), first)


class LineTimingTests(unittest.TestCase):
    def test_first_word_stretched_over_the_silence_starts_at_its_end_minus_a_typical_word(self):
        words = [(100.4, 101.8, 0.2), (101.8, 102.3, 0.9), (102.3, 102.6, 0.9), (102.6, 103.1, 0.9)]
        self.assertAlmostEqual(line_start(words), 101.3)

    def test_ordinary_or_single_long_words_keep_their_start(self):
        self.assertEqual(line_start([(10.0, 10.4, 0.9), (10.4, 10.9, 0.9), (10.9, 11.3, 0.9)]), 10.0)
        self.assertEqual(line_start([(10.0, 13.0, 0.9)]), 10.0)  # one held word, nothing to compare with

    def test_unsure_runs_groups_consecutive_low_confidence_lines(self):
        self.assertEqual(unsure_runs([0.5, 0.05, 0.06, 0.8, 0.1]), [(1, 3), (4, 5)])
        self.assertEqual(unsure_runs([0.5, 0.3]), [])

    def test_unsure_runs_includes_silent_lines_and_dragged_low_confidence_neighbour(self):
        # Line 1 is silent (placed in an instrumental break) and line 2 has low confidence (<0.35).
        self.assertEqual(unsure_runs([0.9, 0.2, 0.30, 0.8], silent=[False, True, False, False]), [(1, 3)])
        # High-confidence neighbour (>0.35) is not pulled into the run.
        self.assertEqual(unsure_runs([0.9, 0.2, 0.80, 0.8], silent=[False, True, False, False]), [(1, 2)])

    def test_fuse_whisper_ctc_averages_close_lines_and_keeps_whisper_on_large_gaps(self):
        whisp = [(10.0, 12.0, "a"), (20.0, 22.0, "b"), (30.0, 32.0, "c")]
        ctc = [(10.4, 12.4, "a"), (23.0, 25.0, "b"), (30.6, 32.6, "c")]
        self.assertEqual(fuse_whisper_ctc(whisp, ctc), [(10.2, 12.2, "a"), (20.0, 22.0, "b"), (30.3, 32.3, "c")])


class DeviceAndModelTests(unittest.TestCase):
    def test_resolve_device_auto_falls_back_to_cpu_when_cuda_unavailable(self):
        with patch("extractor.align.cuda_available", return_value=False):
            self.assertEqual(resolve_device("auto"), "cpu")
            self.assertEqual(resolve_device("cpu"), "cpu")
            with self.assertRaises(AlignmentError):
                resolve_device("cuda")

    def test_resolve_device_uses_cuda_when_available(self):
        with patch("extractor.align.cuda_available", return_value=True):
            self.assertEqual(resolve_device("auto"), "cuda")
            self.assertEqual(resolve_device("cuda"), "cuda")
            self.assertEqual(resolve_device("cpu"), "cpu")

    def test_list_models_deduplicates_aliases_and_reports_cache(self):
        models = list_models()
        names = [name for name, _ in models]
        self.assertIn("large-v3", names)
        self.assertIn("large-v3-turbo", names)
        self.assertNotIn("large", names)
        self.assertNotIn("turbo", names)
        self.assertTrue(all(isinstance(cached, bool) for _, cached in models))

    def test_cli_list_models_prints_tab_separated_lines(self):
        buf = io.StringIO()
        with patch("extractor.__main__.list_models", return_value=[("small", False), ("large-v3", True)]), patch("sys.__stdout__", buf):
            self.assertEqual(main(["--list-models"]), 0)
        self.assertEqual(buf.getvalue().splitlines(), ["small\t0", "large-v3\t1"])

    def test_cli_parses_model_and_device_defaults(self):
        args = parse_args(["--artist", "A", "--title", "T", "--duration", "120", "in.txt", "-o", "out.lrc"])
        self.assertEqual(args.model, "large-v3")
        self.assertEqual(args.device, "auto")
        args = parse_args(["--model", "small", "--device", "cpu", "--artist", "A", "--title", "T", "--duration", "120", "in.txt", "-o", "out.lrc"])
        self.assertEqual(args.model, "small")
        self.assertEqual(args.device, "cpu")

    def test_align_lines_uses_float32_on_cpu_and_float16_on_cuda(self):
        from pathlib import Path
        from types import SimpleNamespace
        from extractor.align import align_lines

        word = SimpleNamespace(start=1.0, end=2.0, probability=0.9)
        fake_result = SimpleNamespace(segments=[SimpleNamespace(words=[word])])
        fake_model = SimpleNamespace(align=lambda *a, **kw: fake_result)
        calls = []

        def fake_load(model_name, device, compute_type):
            calls.append((model_name, device, compute_type))
            return fake_model

        with patch.dict(sys.modules, {"stable_whisper": SimpleNamespace(load_faster_whisper=fake_load)}):
            align_lines(Path("vocals.wav"), ["hello"], "fr", model_name="small", device="cpu")
            align_lines(Path("vocals.wav"), ["hello"], "fr", model_name="large-v3", device="cuda")

        self.assertEqual(calls, [("small", "cpu", "float32"), ("large-v3", "cuda", "float16")])

    def test_aborted_retry_keeps_the_first_pass(self):
        import warnings
        from pathlib import Path
        from types import SimpleNamespace
        from extractor.align import align_lines

        w = lambda s, e: SimpleNamespace(start=s, end=e, probability=0.9)
        first = SimpleNamespace(segments=[SimpleNamespace(words=[w(1.0, 2.0)]), SimpleNamespace(words=[w(3.0, 3.0)])])

        def fake_align(*a, **kw):
            if "word_dur_factor" in kw:  # the uncapped retry
                warnings.warn("Alignment aborted. Failed word percentage exceeded 30.0% at 01:27.660.")
                return None
            return first

        with patch.dict(sys.modules, {"stable_whisper": SimpleNamespace(load_faster_whisper=lambda *a, **kw: SimpleNamespace(align=fake_align))}):
            timed = align_lines(Path("vocals.wav"), ["a", "b"], "fr", device="cpu")
        self.assertEqual(timed, [(1.0, 2.0, "a"), (3.0, 3.0, "b")])

    def test_failed_vad_pass_falls_back_to_no_vad_when_it_places_more_lines_confidently(self):
        from pathlib import Path
        from types import SimpleNamespace
        from extractor.align import align_lines

        w = lambda s, e, p=0.8: SimpleNamespace(start=s, end=e, probability=p)
        vad_res = SimpleNamespace(segments=[SimpleNamespace(words=[w(1.0, 2.0, 0.7)]), SimpleNamespace(words=[w(3.0, 3.0, 0.2)])])
        plain_res = SimpleNamespace(segments=[SimpleNamespace(words=[w(1.0, 2.0, 0.8)]), SimpleNamespace(words=[w(5.0, 7.0, 0.8)])])
        seen = []

        def fake_align(*a, **kw):
            seen.append((kw.get("vad"), "word_dur_factor" in kw))
            return vad_res if kw.get("vad") else plain_res

        with patch.dict(sys.modules, {"stable_whisper": SimpleNamespace(load_faster_whisper=lambda *a, **kw: SimpleNamespace(align=fake_align))}):
            timed = align_lines(Path("vocals.wav"), ["a", "b"], "fr", device="cpu")
        self.assertEqual(timed, [(1.0, 2.0, "a"), (5.0, 7.0, "b")])
        self.assertEqual(seen, [(True, False), (False, False)])

    def test_failed_vad_pass_keeps_vad_and_runs_uncapped_retry_when_no_vad_loses_confidence(self):
        from pathlib import Path
        from types import SimpleNamespace
        from extractor.align import align_lines

        w = lambda s, e, p=0.8: SimpleNamespace(start=s, end=e, probability=p)
        vad_res = SimpleNamespace(segments=[SimpleNamespace(words=[w(1.0, 2.0, 0.9)]), SimpleNamespace(words=[w(5.0, 5.0, 0.5)])])
        plain_res = SimpleNamespace(segments=[SimpleNamespace(words=[w(1.0, 2.0, 0.2)]), SimpleNamespace(words=[w(3.0, 4.0, 0.2)])])
        retry_res = SimpleNamespace(segments=[SimpleNamespace(words=[w(1.1, 2.1, 0.9)]), SimpleNamespace(words=[w(3.0, 4.0, 0.8)])])

        def fake_align(*a, **kw):
            if "word_dur_factor" in kw:
                return retry_res
            return vad_res if kw.get("vad") else plain_res

        with patch.dict(sys.modules, {"stable_whisper": SimpleNamespace(load_faster_whisper=lambda *a, **kw: SimpleNamespace(align=fake_align))}):
            timed = align_lines(Path("vocals.wav"), ["a", "b"], "fr", device="cpu")
        self.assertEqual(timed, [(1.0, 2.0, "a"), (3.0, 4.0, "b")])

    def test_align_lines_routes_english_directly_to_ctc(self):
        from pathlib import Path
        from extractor.align import align_lines

        with patch("extractor.align.align_ctc", return_value=[(1.0, 2.0, "hello")]) as mock_ctc:
            timed = align_lines(Path("vocals_bs.wav"), ["hello"], "en", device="cpu")
        self.assertEqual(timed, [(1.0, 2.0, "hello")])
        mock_ctc.assert_called_once()


class MissingModelsAndStagesTests(unittest.TestCase):
    def test_missing_models_english_skips_whisper_on_cuda_and_cpu(self):
        with (
            patch("extractor.align.is_bs_roformer_cached", return_value=False),
            patch("extractor.align.is_htdemucs_cached", return_value=False),
            patch("extractor.align.is_whisper_cached", return_value=False),
            patch("extractor.align.is_ctc_cached", return_value=False),
        ):
            cuda = missing_models("en", model_name="large-v3", device="cuda")
            cpu = missing_models("en", model_name="large-v3", device="cpu")
        self.assertEqual([n for n, _ in cuda], ["BS-RoFormer", "English alignment model (HuBERT-large)"])
        self.assertEqual([n for n, _ in cpu], ["htdemucs", "English alignment model (HuBERT-large)"])

    def test_missing_models_zh_ja_include_vocal_whisper_and_ctc(self):
        with (
            patch("extractor.align.is_bs_roformer_cached", return_value=False),
            patch("extractor.align.is_htdemucs_cached", return_value=False),
            patch("extractor.align.is_whisper_cached", return_value=False),
            patch("extractor.align.is_ctc_cached", return_value=False),
        ):
            zh_cuda = missing_models("zh", model_name="small", device="cuda")
            ja_cpu = missing_models("ja", model_name="large-v3", device="cpu")
        self.assertEqual(zh_cuda, [("BS-RoFormer", 640), ("Whisper small", 480), ("Chinese alignment model (Wav2Vec2)", 1270)])
        self.assertEqual(ja_cpu, [("htdemucs", 80), ("Whisper large-v3", 3000), ("Japanese alignment model (Wav2Vec2)", 1270)])

    def test_missing_models_other_languages_skip_ctc_and_cached_returns_empty(self):
        with (
            patch("extractor.align.is_bs_roformer_cached", return_value=False),
            patch("extractor.align.is_htdemucs_cached", return_value=False),
            patch("extractor.align.is_whisper_cached", return_value=False),
            patch("extractor.align.is_ctc_cached", return_value=False),
        ):
            fr_cuda = missing_models("fr", model_name="medium", device="cuda")
            fr_cpu = missing_models("fr", model_name="medium", device="cpu")
        self.assertEqual(fr_cuda, [("BS-RoFormer", 640), ("Whisper medium", 1500)])
        self.assertEqual(fr_cpu, [("htdemucs", 80), ("Whisper medium", 1500)])

        with (
            patch("extractor.align.is_bs_roformer_cached", return_value=True),
            patch("extractor.align.is_whisper_cached", return_value=True),
            patch("extractor.align.is_ctc_cached", return_value=True),
        ):
            self.assertEqual(missing_models("zh", model_name="large-v3", device="cuda"), [])

    def test_cli_check_missing_prints_tab_separated_models(self):
        import tempfile
        from pathlib import Path

        with tempfile.TemporaryDirectory() as tmp:
            lyrics_file = Path(tmp) / "lyrics.txt"
            lyrics_file.write_text("你好世界\n", encoding="utf-8")
            buf = io.StringIO()
            with (
                patch("extractor.__main__.resolve_device", return_value="cuda"),
                patch("extractor.__main__.missing_models", return_value=[("BS-RoFormer", 640), ("Whisper large-v3", 3000)]),
                patch("sys.__stdout__", buf),
            ):
                rc = main(["--check-missing", "--model", "large-v3", "--device", "auto", str(lyrics_file)])
        self.assertEqual(rc, 0)
        self.assertEqual(buf.getvalue().splitlines(), ["BS-RoFormer\t640", "Whisper large-v3\t3000"])

    def test_whisper_emits_download_stage_only_when_uncached(self):
        from pathlib import Path
        from types import SimpleNamespace
        from extractor.align import align_lines

        word = SimpleNamespace(start=1.0, end=2.0, probability=0.9)
        fake_result = SimpleNamespace(segments=[SimpleNamespace(words=[word])])
        fake_model = SimpleNamespace(align=lambda *a, **kw: fake_result)
        stages_uncached: list[str] = []
        stages_cached: list[str] = []

        with patch.dict(sys.modules, {"stable_whisper": SimpleNamespace(load_faster_whisper=lambda *a, **kw: fake_model)}):
            with patch("extractor.align.is_whisper_cached", return_value=False):
                align_lines(Path("vocals.wav"), ["bonjour"], "fr", model_name="small", device="cpu", on_stage=stages_uncached.append)
            with patch("extractor.align.is_whisper_cached", return_value=True):
                align_lines(Path("vocals.wav"), ["bonjour"], "fr", model_name="small", device="cpu", on_stage=stages_cached.append)

        self.assertEqual(stages_uncached, ["3/3 Downloading Whisper small (~480 MB)...", "3/3 Aligning lyrics"])
        self.assertEqual(stages_cached, [])


if __name__ == "__main__":
    unittest.main()
