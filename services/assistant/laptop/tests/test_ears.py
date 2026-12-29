"""Two transcripts become one sentence, and one command."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import numpy as np

import search_server as S
import tts
from ears import merge
from modules.asr.user_speech import build, toks


def heard(gip, whisper):
    return merge(build({"main": gip, "alt_whisper": whisper})["slots"], toks(gip), whisper)


class Ears(unittest.TestCase):
    def test_foreign_names_come_from_whisper(self):
        self.assertEqual(heard("tìm đo năm trăm trên gu gồ", "Tìm Donald Trump trên Google."), "tìm Donald Trump trên Google")
        self.assertEqual(heard("vào trang tuổi trẻ", "Đò vào trang tuổi trẻ."), "vào trang tuổi trẻ")
        self.assertEqual(heard("phóng to chữ lên", "Vóng to chữ lên."), "phóng to chữ lên")

    def test_a_command_from_two_transcripts(self):
        agreed = lambda gip, whisper: S.agreed(heard(gip, whisper), [gip, whisper])
        self.assertIn("Donald+Trump".lower(), agreed("tìm đo năm trăm trên gu gồ", "Tìm Donald Trump trên Google.")[0]["args"]["url"].lower())
        self.assertEqual(agreed("mở cáp mới", "Mở tab mới.")[0]["name"], "new_tab")
        self.assertIsNone(agreed("đóng tắt này lại", "Đóng phát này lại."))
        self.assertIsNone(S.agreed("abc", ["cuộn xuống", "cuộn lên"]))


class Voice(unittest.TestCase):
    def test_what_is_read(self):
        self.assertEqual(tts.readable("Man Utd thua Arsenal 2-3 trên sân."), "Man Utd thua Arsenal hai ba trên sân.")
        self.assertEqual(tts.readable("Theo vov.vn, trời 32-35 độ, ngày 2-3."), "Theo VOV, trời 32-35 độ, ngày 2-3.")

    def test_cut_only_where_it_is_quiet(self):
        loud, quiet = np.full(48_000, 0.5, np.float32), np.zeros(4_800, np.float32)
        parts = list(tts.pieces([loud, quiet, loud]))
        self.assertEqual(len(parts), 2)
        self.assertEqual(sum(map(len, parts)), 48_000 * 2 + 4_800)
        self.assertEqual(len(list(tts.pieces([loud, loud]))), 1)


if __name__ == "__main__":
    unittest.main()
