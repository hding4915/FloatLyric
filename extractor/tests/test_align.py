import io
import unittest
from unittest.mock import patch

from extractor.__main__ import main, parse_args
from extractor.align import AlignmentError, line_start, list_models, patch_failed_lines, resolve_device, unsure_runs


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

        with patch("stable_whisper.load_faster_whisper", side_effect=fake_load):
            align_lines(Path("vocals.wav"), ["hello"], "en", model_name="small", device="cpu")
            align_lines(Path("vocals.wav"), ["hello"], "en", model_name="large-v3", device="cuda")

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

        with patch("stable_whisper.load_faster_whisper", return_value=SimpleNamespace(align=fake_align)):
            timed = align_lines(Path("vocals.wav"), ["a", "b"], "zh", device="cpu")
        self.assertEqual(timed, [(1.0, 2.0, "a"), (3.0, 3.0, "b")])


if __name__ == "__main__":
    unittest.main()
