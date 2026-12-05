import unittest

from extractor.search import pick_official

ARTIST = "YOASOBI"


def entry(vid, duration, *, channel="Someone", description="", title=""):
    return {"id": vid, "duration": duration, "channel": channel, "description": description, "title": title}


class PickOfficialTests(unittest.TestCase):
    def test_topic_channel_or_provided_to_youtube_qualifies(self):
        topic = entry("topic", 200, channel="YOASOBI - Topic")
        provided = entry("prov", 200, description="Provided to YouTube by Sony Music\n\nIdol")
        self.assertEqual(pick_official([topic], ARTIST, 200)["id"], "topic")
        self.assertEqual(pick_official([provided], ARTIST, 200)["id"], "prov")

    def test_unofficial_uploads_are_ignored(self):
        mv = entry("mv", 200, channel="YOASOBI", description="Official music video")
        other_topic = entry("other", 200, channel="Ado - Topic")
        quoted = entry("quoted", 200, description="Lyrics. Provided to YouTube by nobody")
        self.assertIsNone(pick_official([mv, other_topic, quoted], ARTIST, 200))

    def test_duration_must_be_within_two_seconds(self):
        far = entry("far", 203, channel="YOASOBI - Topic")
        edge = entry("edge", 198, channel="YOASOBI - Topic")
        self.assertEqual(pick_official([far, edge], ARTIST, 200)["id"], "edge")
        self.assertIsNone(pick_official([far], ARTIST, 200))

    def test_closest_duration_wins(self):
        a = entry("a", 201.5, channel="YOASOBI - Topic")
        b = entry("b", 199.6, description="Provided to YouTube by X")
        self.assertEqual(pick_official([a, b], ARTIST, 200)["id"], "b")

    def test_topic_channel_match_ignores_case(self):
        self.assertIsNotNone(pick_official([entry("t", 200, channel="yoasobi - topic")], ARTIST, 200))

    def test_broken_entries_are_skipped(self):
        # yt-dlp with ignoreerrors yields None for videos it could not extract.
        entries = [None, {"id": "x", "channel": "YOASOBI - Topic"}, entry("ok", 200, channel="YOASOBI - Topic")]
        self.assertEqual(pick_official(entries, ARTIST, 200)["id"], "ok")

    def test_rejects_instrumental_and_prefers_non_variant_matching_title(self):
        inst = entry("inst", 200.0, channel="YOASOBI - Topic", title="Idol (Instrumental)")
        alt = entry("alt", 200.0, channel="YOASOBI - Topic", title="Idol (Alternate Version)")
        orig = entry("orig", 200.5, channel="YOASOBI - Topic", title="Idol")
        other = entry("other", 200.0, channel="YOASOBI - Topic", title="Different Song")
        self.assertEqual(pick_official([inst, alt, other, orig], ARTIST, 200, title="Idol")["id"], "orig")
        self.assertIsNone(pick_official([inst], ARTIST, 200, title="Idol"))


if __name__ == "__main__":
    unittest.main()
