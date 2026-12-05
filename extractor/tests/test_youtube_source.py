import tempfile
import unittest
from pathlib import Path

from extractor.youtube_source import YouTubeSourceError, fetch_official_audio

SEARCH = {"entries": [
    None,
    {"id": "mvmvmvmvmv1", "duration": 200, "channel": "YOASOBI", "description": "MV"},
    {"id": "topictopic1", "duration": 201, "channel": "YOASOBI - Topic", "description": ""},
]}


class FakeYdl:
    """Answers searches with SEARCH and 'downloads' by writing source.webm."""
    downloads = 0

    def __init__(self, options):
        self.options = options

    def __enter__(self):
        return self

    def __exit__(self, *_):
        return False

    def extract_info(self, url, download=True):
        if url.startswith("ytsearch"):
            return SEARCH
        FakeYdl.downloads += 1
        out = Path(self.options["outtmpl"].replace("%(ext)s", "webm"))
        out.write_bytes(b"audio")
        return {"title": "Idol", "duration": 201, "requested_downloads": [{"filepath": str(out)}]}


class FetchOfficialAudioTests(unittest.TestCase):
    def fetch(self, root, duration=200):
        return fetch_official_audio("YOASOBI", "Idol", duration, data_root=root,
                                    ydl_factory=FakeYdl, runtime_installer=lambda d: d / "deno.exe")

    def test_second_run_reuses_the_cached_audio(self):
        FakeYdl.downloads = 0
        with tempfile.TemporaryDirectory() as root:
            first = self.fetch(Path(root))
            second = self.fetch(Path(root))
        self.assertEqual(first.video_id, "topictopic1")
        self.assertFalse(first.reused)
        self.assertTrue(second.reused)
        self.assertEqual(second.audio_path, first.audio_path)
        self.assertEqual(FakeYdl.downloads, 1)

    def test_second_run_skips_the_search(self):
        searches = []

        class CountingYdl(FakeYdl):
            def extract_info(self, url, download=True):
                if url.startswith("ytsearch"):
                    searches.append(url)
                return super().extract_info(url, download)

        with tempfile.TemporaryDirectory() as root:
            fetch = lambda: fetch_official_audio("YOASOBI", "Idol", 200, data_root=Path(root),
                                                 ydl_factory=CountingYdl, runtime_installer=lambda d: d / "deno.exe")
            fetch()
            second = fetch()
            self.assertEqual((len(searches), second.video_id, second.reused), (1, "topictopic1", True))
            # audio gone (cache cleared): search again rather than fail
            for f in (Path(root) / "media" / "youtube" / "topictopic1").iterdir():
                f.unlink()
            fetch()
        self.assertEqual(len(searches), 2)

    def test_no_official_match_is_an_error(self):
        with tempfile.TemporaryDirectory() as root, self.assertRaisesRegex(YouTubeSourceError, "No official"):
            self.fetch(Path(root), duration=300)


if __name__ == "__main__":
    unittest.main()
