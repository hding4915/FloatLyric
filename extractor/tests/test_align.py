import io
import sys
import unittest
from unittest.mock import patch

from extractor.__main__ import main, parse_args
from extractor.align import AlignmentError, anchor_to_lines, line_start, list_models, missing_models, patch_failed_lines, resolve_device, unsure_runs
from extractor.ctc import SAMPLE_RATE, _extend_end_rms, fuse_whisper_ctc
from extractor.lyrics import TimedLine, parse_anchored_lines


class PatchFailedLinesTests(unittest.TestCase):
    def test_failed_line_takes_the_retry_time_other_lines_keep_theirs(self):
        # "Endlessly" came back with zero duration at the next line's start.
        first = [TimedLine(60.0, 63.2, "a"), TimedLine(72.2, 72.2, "Endlessly"), TimedLine(72.2, 74.0, "Ah")]
        retry = [TimedLine(60.1, 63.3, "a"), TimedLine(63.7, 66.2, "Endlessly"), TimedLine(66.7, 68.0, "Ah")]
        self.assertEqual(
            patch_failed_lines(first, retry),
            [TimedLine(60.0, 63.2, "a"), TimedLine(63.7, 66.2, "Endlessly"), TimedLine(72.2, 74.0, "Ah")],
        )

    def test_retry_time_out_of_order_is_not_used(self):
        first = [TimedLine(10.0, 12.0, "a"), TimedLine(20.0, 20.0, "b"), TimedLine(20.0, 22.0, "c")]
        retry = [TimedLine(10.0, 12.0, "a"), TimedLine(25.0, 26.0, "b"), TimedLine(20.0, 22.0, "c")]
        self.assertEqual(patch_failed_lines(first, retry), first)

    def test_retry_that_failed_too_is_not_used(self):
        first = [TimedLine(10.0, 12.0, "a"), TimedLine(20.0, 20.0, "b"), TimedLine(20.0, 22.0, "c")]
        retry = [TimedLine(10.0, 12.0, "a"), TimedLine(15.0, 15.0, "b"), TimedLine(20.0, 22.0, "c")]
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

    def test_fuse_whisper_ctc_averages_close_lines_and_keeps_ctc_words_and_end(self):
        whisp = [
            TimedLine(10.0, 12.0, "風起", ((10.0, "風"), (11.0, "起"))),
            TimedLine(20.0, 22.0, "霧散", ((20.0, "霧"), (21.0, "散"))),
            TimedLine(30.0, 32.0, "雲開", ((30.0, "雲"), (31.0, "開"))),
        ]
        ctc = [
            TimedLine(10.4, 12.8, "風起", ((10.4, "風"), (11.4, "起"))),
            TimedLine(23.0, 25.0, "霧散", ((23.0, "霧"), (24.0, "散"))),
            TimedLine(30.6, 33.0, "雲開", ((30.6, "雲"), (31.6, "開"))),
        ]
        fused = fuse_whisper_ctc(whisp, ctc)
        self.assertEqual([(l.start, l.end, l.text) for l in fused], [(10.2, 12.8, "風起"), (20.0, 22.0, "霧散"), (30.3, 33.0, "雲開")])
        # Keeps CTC's frame-locked word starts without linear stretching.
        self.assertEqual(fused[0].words, ((10.4, "風"), (11.4, "起")))
        # Disagreed and not fused: Word Timing is dropped.
        self.assertEqual(fused[1].words, ())
        self.assertEqual(fused[2].words, ((30.6, "雲"), (31.6, "開")))

    def test_fuse_whisper_ctc_keeps_ctc_words_on_consensus_and_drops_when_ctc_untrusted(self):
        whisp = [
            TimedLine(10.0, 12.0, "風起"),  # Whisper words absent, but line starts agree within max_gap
            TimedLine(20.0, 22.0, "雲開", ((20.0, "雲"), (21.0, "開"))),
        ]
        ctc = [
            TimedLine(10.2, 12.5, "風起", ((10.2, "風"), (11.2, "起"))),
            TimedLine(20.2, 22.5, "雲開"),  # untrusted on CTC side (low confidence)
        ]
        fused = fuse_whisper_ctc(whisp, ctc)
        self.assertEqual(fused[0].words, ((10.2, "風"), (11.2, "起")))
        self.assertEqual(fused[1].words, ())

    def test_extend_end_rms_tracks_vocal_sustain_and_respects_next_start(self):
        import numpy as np

        # 5 s audio: vocal sustain from 1.0s to 2.6s, silence afterwards.
        audio = np.zeros(SAMPLE_RATE * 5, dtype=np.float32)
        audio[int(1.0 * SAMPLE_RATE) : int(2.6 * SAMPLE_RATE)] = 0.2
        ext = _extend_end_rms(audio, line_start=1.0, end_t=1.8, next_start=4.0)
        self.assertGreaterEqual(ext, 2.55)
        self.assertLessEqual(ext, 2.65)
        # Never crosses next_start.
        capped = _extend_end_rms(audio, line_start=1.0, end_t=1.8, next_start=2.2)
        self.assertAlmostEqual(capped, 2.2)

    def test_parse_anchored_lines_detects_timed_lrc_and_falls_back_for_plain(self):
        self.assertEqual(parse_anchored_lines("Hello\nWorld\n"), (["Hello", "World"], None))
        lrc = "[offset:+500]\n[00:10.50]<00:10.50>Hello <00:11.00>world<00:11.50>\n[00:15.50]\n[00:20.50]Second line\n"
        lines, anchors = parse_anchored_lines(lrc)
        self.assertEqual(lines, ["Hello world", "Second line"])
        self.assertEqual(anchors, [10.0, 20.0])

    def test_anchor_to_lines_removes_global_offset_and_protects_drifted_lines(self):
        # YouTube audio is +0.5s later than the existing LRC; line 2 drifted by -4.0s (e.g. humming).
        timed = [
            TimedLine(10.5, 12.5, "Line one", ((10.5, "Line "), (11.3, "one"))),
            TimedLine(16.5, 18.0, "Hmm-mm", ((16.5, "Hmm-mm"),)),
            TimedLine(30.6, 32.8, "Line three", ((30.6, "Line "), (31.4, "three"))),
        ]
        anchored = anchor_to_lines(timed, [10.0, 20.0, 30.0], track_end=40.0)
        # Global delta is +0.5s: line 1 & 3 keep anchor starts and get -0.5s shifted word timing.
        self.assertEqual(anchored[0].start, 10.0)
        self.assertAlmostEqual(anchored[0].end, 12.0)
        self.assertEqual(anchored[0].words, ((10.0, "Line "), (10.8, "one")))
        # Line 2 drifted >1.0s: keeps anchor start (20.0), drops word timing.
        self.assertEqual(anchored[1], TimedLine(20.0, 30.0, "Hmm-mm", ()))
        self.assertEqual(anchored[2].start, 30.0)
        self.assertAlmostEqual(anchored[2].end, 32.3)
        self.assertEqual(anchored[2].words, ((30.1, "Line "), (30.9, "three")))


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
        self.assertEqual([(l.start, l.end, l.text) for l in timed], [(1.0, 2.0, "a"), (3.0, 3.0, "b")])
        self.assertEqual(timed[1].words, ())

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
        self.assertEqual([(l.start, l.end, l.text) for l in timed], [(1.0, 2.0, "a"), (5.0, 7.0, "b")])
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
        self.assertEqual([(l.start, l.end, l.text) for l in timed], [(1.0, 2.0, "a"), (3.0, 4.0, "b")])

    def test_align_lines_routes_english_directly_to_ctc(self):
        from pathlib import Path
        from extractor.align import align_lines

        expected = [TimedLine(1.0, 2.0, "hello", ((1.0, "hello"),))]
        with patch("extractor.align.align_ctc", return_value=expected) as mock_ctc:
            timed = align_lines(Path("vocals_bs.wav"), ["hello"], "en", device="cpu")
        self.assertEqual(timed, expected)
        mock_ctc.assert_called_once()

    def test_untrusted_low_confidence_line_drops_word_tags(self):
        from pathlib import Path
        from types import SimpleNamespace
        from extractor.align import align_lines

        w = lambda s, e, p, text: SimpleNamespace(start=s, end=e, probability=p, word=text)
        res = SimpleNamespace(
            segments=[
                SimpleNamespace(words=[w(1.0, 1.4, 0.9, "Bonjour"), w(1.4, 2.0, 0.85, " monde")]),
                SimpleNamespace(words=[w(3.0, 3.5, 0.20, "Au"), w(3.5, 4.0, 0.20, " revoir")]),
            ]
        )
        with patch.dict(sys.modules, {"stable_whisper": SimpleNamespace(load_faster_whisper=lambda *a, **kw: SimpleNamespace(align=lambda *a, **kw: res))}):
            timed = align_lines(Path("vocals.wav"), ["Bonjour monde", "Au revoir"], "fr", device="cpu")
        self.assertEqual(timed[0], TimedLine(1.0, 2.0, "Bonjour monde", ((1.0, "Bonjour "), (1.4, "monde"))))
        self.assertEqual(timed[1], TimedLine(3.0, 4.0, "Au revoir", ()))

    def test_untrusted_unsure_realigned_line_drops_word_tags(self):
        from pathlib import Path
        from types import SimpleNamespace
        from extractor.align import align_lines

        w = lambda s, e, p, text: SimpleNamespace(start=s, end=e, probability=p, word=text)
        first_res = SimpleNamespace(
            segments=[
                SimpleNamespace(words=[w(1.0, 2.0, 0.9, "Un")]),
                SimpleNamespace(words=[w(3.0, 4.0, 0.05, "Deux"), w(4.0, 5.0, 0.05, " trois")]),
                SimpleNamespace(words=[w(10.0, 11.0, 0.9, "Quatre")]),
            ]
        )
        realigned_res = SimpleNamespace(
            segments=[
                SimpleNamespace(words=[w(2.0, 3.0, 0.9, "Deux"), w(3.0, 4.0, 0.9, " trois")]),
            ]
        )
        calls = [first_res, realigned_res]
        fake_audio = [0.0] * (16000 * 15)
        fake_sw_audio = SimpleNamespace(load_audio=lambda *a, **kw: fake_audio)
        fake_sw = SimpleNamespace(load_faster_whisper=lambda *a, **kw: SimpleNamespace(align=lambda *a, **kw: calls.pop(0)))
        with patch.dict(sys.modules, {"stable_whisper": fake_sw, "stable_whisper.audio": fake_sw_audio}):
            timed = align_lines(Path("vocals.wav"), ["Un", "Deux trois", "Quatre"], "fr", device="cpu")
        self.assertEqual(timed[0], TimedLine(1.0, 2.0, "Un", ((1.0, "Un"),)))
        # Line 1 was re-aligned by _realign_unsure: keeps its re-aligned time (2.0 + 2.0 = 4.0..6.0), drops Word Timing.
        self.assertEqual(timed[1], TimedLine(4.0, 6.0, "Deux trois", ()))
        self.assertEqual(timed[2], TimedLine(10.0, 11.0, "Quatre", ((10.0, "Quatre"),)))

    def test_untrusted_zh_when_ctc_fails_to_fuse_drops_word_tags(self):
        from pathlib import Path
        from types import SimpleNamespace
        from extractor.align import align_lines

        w = lambda s, e, p, text: SimpleNamespace(start=s, end=e, probability=p, word=text)
        res = SimpleNamespace(segments=[SimpleNamespace(words=[w(1.0, 1.5, 0.9, "風"), w(1.5, 2.0, 0.9, "起")])])
        with (
            patch.dict(sys.modules, {"stable_whisper": SimpleNamespace(load_faster_whisper=lambda *a, **kw: SimpleNamespace(align=lambda *a, **kw: res))}),
            patch("extractor.align.align_ctc", side_effect=RuntimeError("ctc unavailable")),
        ):
            timed = align_lines(Path("vocals.wav"), ["風起"], "zh", device="cpu")
        self.assertEqual(timed, [TimedLine(1.0, 2.0, "風起", ())])

    def test_ctc_encode_units_cover_en_words_and_cjk_single_chars(self):
        from types import SimpleNamespace
        from extractor.ctc import _encode_lines_with_units

        en_vocab = {c: i + 1 for i, c in enumerate("ABCDEFGHIJKLMNOPQRSTUVWXYZ'|")}
        fake_anyascii = SimpleNamespace(anyascii=lambda s: s)
        with patch.dict(sys.modules, {"anyascii": fake_anyascii}):
            toks, ranges, units = _encode_lines_with_units(["Hello, — world!"], "en", en_vocab)
        self.assertEqual(len(ranges), 1)
        self.assertEqual([u[0] for u in units[0]], ["Hello, — ", "world!"])
        self.assertEqual("".join(u[0] for u in units[0]), "Hello, — world!")
        self.assertEqual(units[0][0][1], ranges[0][0])
        self.assertEqual(units[0][-1][2], ranges[0][1])

        zh_vocab = {"我": 1, "爱": 2, "你": 3, "B": 4, "A": 5, "Y": 6}
        fake_pypinyin = SimpleNamespace(Style=SimpleNamespace(TONE3=0, NORMAL=1), lazy_pinyin=lambda ch, style=0: [""])
        with (
            patch.dict(sys.modules, {"pypinyin": fake_pypinyin}),
            patch("extractor.ctc._to_simplified", side_effect=lambda s: s.replace("愛", "爱")),
        ):
            _, _, zh_units = _encode_lines_with_units(["我愛你 baby!"], "zh", zh_vocab)
        self.assertEqual([u[0] for u in zh_units[0]], ["我", "愛", "你 ", "baby!"])

        ja_vocab = {"夜": 1, "に": 2, "か": 3, "け": 4, "る": 5}
        fake_tagger = lambda _raw: [
            SimpleNamespace(surface="夜", feature=SimpleNamespace(kana="ヨル")),
            SimpleNamespace(surface="に", feature=SimpleNamespace(kana="ニ")),
            SimpleNamespace(surface="駆ける", feature=SimpleNamespace(kana="カケル")),
        ]
        fake_jaconv = SimpleNamespace(kata2hira=lambda s: s.replace("カケル", "かける"))
        with (
            patch.dict(sys.modules, {"jaconv": fake_jaconv}),
            patch("extractor.ctc._get_ja_tagger", return_value=fake_tagger),
        ):
            _, _, ja_units = _encode_lines_with_units(["夜に駆ける"], "ja", ja_vocab)
        self.assertEqual([u[0] for u in ja_units[0]], ["夜", "に", "駆", "け", "る"])
        self.assertEqual([u[3] for u in ja_units[0][2:]], [0.0, 1 / 3, 2 / 3])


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
