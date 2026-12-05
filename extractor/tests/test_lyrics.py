import unittest

from extractor.lyrics import clean_lines, detect_language, format_lrc


class CleanLinesTests(unittest.TestCase):
    def test_drops_blank_lines_and_section_labels_keeps_repeats(self):
        text = "\ufeff[Chorus]\nLa la la\n\n  (Verse 2)  \nHello there\nLa la la\n【サビ】\n(Pre-Chorus)\n"
        self.assertEqual(clean_lines(text), ["La la la", "Hello there", "La la la"])

    def test_parenthesised_lyrics_are_kept(self):
        self.assertEqual(clean_lines("(Oh baby, baby)\n（ずっと）"), ["(Oh baby, baby)", "（ずっと）"])

    def test_lines_with_nothing_to_sing_are_dropped(self):
        # Nothing for the aligner to place: punctuation or music notes only.
        self.assertEqual(clean_lines("♪ ♪\n...\nHey"), ["Hey"])

    def test_genius_recommendations_are_dropped(self):
        text = (
            "[主歌 1]\n垂眸見 故城盡焚\n\nYou might also like\nHsin’s Wish\nWuthering Waves, Lily Kate & 沐可Linda (CHN)\n"
            "清仙谣 (Clarity of the Transcendent) (Instrumental)\nWuthering Waves, win7mus & 玄觞 (Xuan Shang)\n"
            "Outside the Mountain\nWuthering Waves, xBay & 宫阁 (GONG) (CHN)\n\n[主歌 3]\n山中影不知晨昏"
        )
        self.assertEqual(clean_lines(text), ["垂眸見 故城盡焚", "山中影不知晨昏"])

    def test_lyrics_after_recommendations_survive_without_a_label(self):
        # at most 3 songs: a seventh line is sung again even with no section label before it
        self.assertEqual(clean_lines("Line\nYou might also like\nA\nB\nC\nD\nE\nF\nSung again"), ["Line", "Sung again"])


class DetectLanguageTests(unittest.TestCase):
    def test_any_kana_is_japanese(self):
        self.assertEqual(detect_language(["無敵の笑顔で", "Hello"]), "ja")
        self.assertEqual(detect_language(["アイドル"]), "ja")

    def test_han_without_kana_is_chinese(self):
        self.assertEqual(detect_language(["我愛你", "baby"]), "zh")

    def test_otherwise_english(self):
        self.assertEqual(detect_language(["Hello, it's me"]), "en")


class FormatLrcTests(unittest.TestCase):
    def test_lines_are_timed_at_their_start(self):
        lrc = format_lrc([(1.0, 3.0, "One"), (3.5, 65.126, "Two")], track_end=66)
        self.assertEqual(lrc, "[00:01.00]One\n[00:03.50]Two\n")

    def test_gap_over_three_seconds_gets_an_empty_line_at_the_line_end(self):
        lrc = format_lrc([(1.0, 2.0, "One"), (5.0, 6.0, "Two"), (9.01, 10.0, "Three")], track_end=20)
        self.assertEqual(lrc, "[00:01.00]One\n[00:05.00]Two\n[00:06.00]\n[00:09.01]Three\n[00:10.00]\n")

    def test_minutes_and_rounding(self):
        self.assertEqual(format_lrc([(125.999, 126.5, "X")], track_end=127), "[02:06.00]X\n")


if __name__ == "__main__":
    unittest.main()
