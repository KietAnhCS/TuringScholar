import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from grounding import Evidence, is_concept, must_look_up

GOLD = "[thanhnien.vn] Giá vàng 23/12\nVàng nhẫn PNJ từ 124,5 đến 129 triệu đồng một lượng, theo ông Trần Duy Phương."
OTHER = "[vietnamnet.vn] Giá vàng 24/12\nBảo Tín Minh Châu bán vàng nhẫn 134,4 triệu đồng. Chú chó tám tháng tuổi."


class Grounding(unittest.TestCase):
    def test_sentences(self):
        evidence = Evidence([GOLD, OTHER], "vàng nhẫn bao nhiêu 25/12/2026")
        for sentence, supported in [
            ("Theo Thanh Niên ngày 23/12, vàng nhẫn PNJ từ 124,5 đến 129 triệu đồng.", True),
            ("Theo VietnamNet, Bảo Tín Minh Châu bán 134,4 triệu đồng.", True),
            ("PNJ bán 124,5 triệu đồng, còn Bảo Tín Minh Châu bán 134,4 triệu đồng.", True),
            ("Chú chó mới 8 tháng tuổi.", True),
            ("Bạn nên xem thêm trước khi mua.", True),
            ("Bảo Tín Minh Châu bán vàng nhẫn 129 triệu đồng.", False),  # the other article's number
            ("Vàng nhẫn ở mức 140 triệu đồng.", False),
            ("Chuyên gia Nguyễn Văn Hưởng dự báo giá tăng.", False),
        ]:
            self.assertEqual(not evidence.missing(sentence), supported, (sentence, evidence.missing(sentence)))
        will = Evidence(["Buffett's will leaves children $20M each"])
        self.assertEqual(will.missing("Mỗi người con của Buffett nhận 20 triệu USD."), [])
        self.assertTrue(will.missing("Mỗi người con của Buffett nhận 30 triệu USD."))
        self.assertTrue(Evidence([]).missing("Có 5 người."))

    def test_citations_point_at_the_passage(self):
        gold = "[thanhnien.vn] Giá vàng\nBài đăng ngày 24/12/2026\nGiá dầu hôm nay ít thay đổi so với hôm qua.\nVàng nhẫn PNJ từ 124,5 đến 129 triệu đồng một lượng."
        will = "[e.vnexpress.net] Buffett's will\nBài đăng ngày 15/12/2026\nHis wife gets $100 million.\nHoward, Susie and Peter get $20M each."
        evidence = Evidence([gold, will], "vàng nhẫn bao nhiêu 25/12/2026")
        [cited] = evidence.citations("Theo Thanh Niên ngày 24/12/2026, vàng nhẫn PNJ từ 124,5 đến 129 triệu đồng.")
        self.assertEqual((cited["source"], cited["quote"][:12]), (1, "Vàng nhẫn PN"))
        self.assertEqual(cited["terms"], ["PNJ", "124,5", "129"])
        [cited] = evidence.citations("Ba con là Howard, Susie và Peter mỗi người nhận 20 triệu USD.")
        self.assertEqual((cited["source"], cited["quote"][:6]), (2, "Howard"))
        self.assertEqual(evidence.citations("Bạn nên xem thêm trước khi mua."), [])
        self.assertEqual(Evidence([]).citations("Có 5 người."), [])
        long = "[a.vn] t\n" + "Câu này không có gì cả. " * 40 + "Tổng cộng có 77 người tham gia ở Huế. " + "Hết chuyện rồi nhé. " * 40
        [cited] = Evidence([long]).citations("Có 77 người tham gia ở Huế.")
        self.assertIn("77", cited["quote"])
        self.assertLessEqual(len(cited["quote"]), 420)

    def test_what_must_be_looked_up(self):
        for question in ("ai làm chủ tịch hội?", "giải nhì thì sao?", "còn Djokovic?", "Thủ tướng giao bao nhiêu?", "giá vàng hôm nay",
                         "lần trước có mấy đội?", "còn vàng nhẫn?", "nó mắc câu ở độ sâu bao nhiêu?"):
            self.assertTrue(must_look_up(question), question)
        for question in ("Docker là gì", "viết giúp mình email xin nghỉ phép một ngày", "xin chào", "bạn là ai", "kể một câu chuyện cười",
                         "dịch sang tiếng Anh: hôm nay trời đẹp quá", "mật khẩu wifi nhà mình là gì?", "giải thích vì sao trời xanh",
                         "cảm ơn nhé", "hôm nay mình buồn quá", "bạn thấy thế nào?", "mình nên học môn nào?"):
            self.assertFalse(must_look_up(question), question)

    def test_general_knowledge_may_explain_only_ideas(self):
        for question in ("Docker là gì", "vì sao trời xanh?"):
            self.assertTrue(is_concept(question), question)
        for question in ("Vì sao ông Nam từ chức?", "vì sao hôm qua kẹt xe?", "chủ tịch hội là ai?"):
            self.assertFalse(is_concept(question), question)


if __name__ == "__main__":
    unittest.main()
