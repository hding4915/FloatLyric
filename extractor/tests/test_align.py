import unittest

from extractor.align import patch_failed_lines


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


if __name__ == "__main__":
    unittest.main()
