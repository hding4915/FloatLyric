import io
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from extractor.__main__ import Failure, main, parse_args, run
from extractor.local_source import LocalAudioError, local_audio


class LocalAudioTests(unittest.TestCase):
    def test_caches_by_content_hash_and_reuses_on_rerun(self):
        with tempfile.TemporaryDirectory() as tmp:
            song = Path(tmp) / "Artist - Song.M4A"
            song.write_bytes(b"audio bytes")
            root = Path(tmp) / "cache"
            first = local_audio(song, data_root=root)
            second = local_audio(song, data_root=root)
            self.assertFalse(first.reused)
            self.assertTrue(second.reused)
            self.assertEqual(first.audio_path, second.audio_path)
            self.assertEqual(first.audio_path, root / "media" / "local" / first.digest / "source.m4a")
            self.assertEqual(first.audio_path.read_bytes(), b"audio bytes")
            self.assertEqual(len(first.digest), 16)

    def test_same_name_different_content_gets_its_own_cache_dir(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "cache"
            song = Path(tmp) / "song.flac"
            song.write_bytes(b"take one")
            first = local_audio(song, data_root=root)
            song.unlink()  # a hard-linked cache copy must not change with the replaced source
            song.write_bytes(b"take two")
            second = local_audio(song, data_root=root)
            self.assertNotEqual(first.digest, second.digest)
            self.assertEqual(first.audio_path.read_bytes(), b"take one")
            self.assertFalse(second.reused)

    def test_missing_or_empty_file_is_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            empty = Path(tmp) / "empty.mp3"
            empty.write_bytes(b"")
            for path in (Path(tmp) / "nope.mp3", empty):
                with self.assertRaisesRegex(LocalAudioError, "not found or empty"):
                    local_audio(path, data_root=Path(tmp))


class CliAudioTests(unittest.TestCase):
    def test_audio_makes_artist_title_and_duration_optional(self):
        args = parse_args(["--audio", "song.flac", "in.txt", "-o", "out.lrc"])
        self.assertEqual((args.audio, args.artist, args.duration), (Path("song.flac"), None, None))
        with patch("sys.stderr", io.StringIO()), self.assertRaises(SystemExit):
            parse_args(["in.txt", "-o", "out.lrc"])  # without --audio the YouTube search still needs them

    def test_audio_skips_youtube_and_reads_track_end_from_the_stem(self):
        with tempfile.TemporaryDirectory() as tmp:
            lyrics, out, song = Path(tmp) / "lyrics.txt", Path(tmp) / "out.lrc", Path(tmp) / "song.flac"
            lyrics.write_text("hello\n", encoding="utf-8")
            song.write_bytes(b"audio")
            seen = {}

            def fake_separate(audio, device, on_stage=None):
                seen["separated"] = audio
                return Path(tmp) / "vocals_bs.wav"

            with (
                patch("extractor.local_source.data_dir", return_value=Path(tmp) / "cache"),
                patch("extractor.__main__.fetch_official_audio", side_effect=AssertionError("searched YouTube")),
                patch("extractor.__main__.resolve_device", return_value="cpu"),
                patch("extractor.__main__.separate_vocals", side_effect=fake_separate),
                patch("extractor.__main__.align_lines", return_value=[(1.0, 2.0, "hello")]),
                patch("extractor.__main__.stem_duration", return_value=10.0),
                patch("sys.__stdout__", io.StringIO()),
            ):
                rc = main(["--audio", str(song), str(lyrics), "-o", str(out)])
            self.assertEqual(rc, 0)
            self.assertEqual(seen["separated"].parent.parent.name, "local")
            # the 8 s gap to the stem's end adds the closing empty line
            self.assertEqual(out.read_text(encoding="utf-8"), "[00:01.00]hello\n[00:02.00]\n")

    def test_missing_audio_file_is_a_failure_reason(self):
        with tempfile.TemporaryDirectory() as tmp:
            lyrics = Path(tmp) / "lyrics.txt"
            lyrics.write_text("hello\n", encoding="utf-8")
            args = parse_args(["--audio", str(Path(tmp) / "nope.flac"), str(lyrics), "-o", str(Path(tmp) / "o.lrc")])
            with patch("extractor.__main__.resolve_device", return_value="cpu"), patch("sys.__stdout__", io.StringIO()), \
                    self.assertRaisesRegex(Failure, "Audio file not found or empty"):
                run(args)


if __name__ == "__main__":
    unittest.main()
