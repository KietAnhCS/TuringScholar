import datetime
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from scholar import conference_answer, facts, paper_request  # noqa: E402

TODAY = datetime.date(2026, 12, 29)
CONFERENCES = [
    {"name": "SIGIR 2027", "acronym": "SIGIR", "year": 2027, "rank": "A*", "place": "San Jose, USA",
     "deadline": "2027-01-21", "link": "https://sigir.org"},
    {"name": "ICME 2027", "acronym": "ICME", "year": 2027, "rank": "A", "place": "Xiamen, China",
     "deadline": "2026-12-30", "link": "https://icme.org"},
    {"name": "SCI", "rank": "", "place": "Hà Nội", "deadline": "2026-12-30", "link": "https://sci.co"},
    {"name": "Old", "acronym": "OLD", "year": 2026, "place": "Huế", "deadline": "2026-01-01", "link": "https://old.org"},
]


class PaperRequestTest(unittest.TestCase):
    def test_reads_the_filters_from_the_words(self):
        request = paper_request("tìm bài báo hạng A* có pdf về retrieval augmented generation từ 2024", TODAY)
        self.assertEqual(request.topic, "retrieval augmented generation")
        self.assertEqual(request.filters, {"kind": "paper", "yearFrom": 2024, "minTier": 8, "pdf": "true"})
        self.assertFalse(request.needs_english)

    def test_vietnamese_topic_order_and_this_year(self):
        request = paper_request("cho mình mấy bài báo mới nhất về mô hình ngôn ngữ lớn", TODAY)
        self.assertEqual((request.topic, request.filters["sort"]), ("mô hình ngôn ngữ lớn", "date"))
        self.assertTrue(request.needs_english)
        self.assertEqual(paper_request("paper về YOLO năm nay", TODAY).filters["yearFrom"], 2026)
        self.assertEqual(paper_request("bài báo trích dẫn nhiều nhất về BIM", TODAY).filters["sort"], "citations")

    def test_a_quartile_alone_means_that_quartile(self):
        self.assertEqual(paper_request("bài báo Q1 về YOLO", TODAY).filters["rank"], "Q1")
        for question in ("bài báo Q1 trở lên về YOLO", "bài báo Q1 hoặc A* về YOLO", "bài báo A* về YOLO"):
            request = paper_request(question, TODAY)
            self.assertNotIn("rank", request.filters, question)
            self.assertEqual(request.topic, "YOLO", question)

    def test_the_facts_of_a_paper_are_given_to_the_model(self):
        paper = {"publishedAt": "2023-04-01", "info": {"kind": "paper", "venue": "ACM Computing Surveys", "rank": "Q1",
                                                       "pdfUrl": "https://a.org/x.pdf", "citations": 12}}
        self.assertEqual(facts(paper), "Nơi đăng: ACM Computing Surveys · Hạng Q1 · Năm 2023 · Có PDF để đọc · 12 trích dẫn\n")
        self.assertEqual(facts({"info": {"kind": "news"}}), "")

    def test_the_topic_keeps_its_own_words(self):
        self.assertEqual(paper_request("tìm bài báo về khoa học dữ liệu cho công trình xây dựng", TODAY).topic,
                         "khoa học dữ liệu cho công trình xây dựng")
        request = paper_request("paper từ 2020 trở về sau về trích xuất bảng từ PDF", TODAY)
        self.assertEqual(request.filters, {"kind": "paper", "yearFrom": 2020})  # "từ PDF" is the topic, not a filter
        self.assertEqual(request.topic, "trích xuất bảng từ PDF")
        for question in ("nghiên cứu sinh cần điều kiện gì", "viện nghiên cứu toán ở đâu", "công trình cầu Cần Thơ"):
            self.assertIsNone(paper_request(question, TODAY), question)

    def test_news_writing_and_talk_about_a_page_are_not_paper_searches(self):
        for question in ("tin công nghệ về chip AI", "viết giúp mình bài báo về AI", "tóm tắt bài báo này",
                         "tìm bài báo về AI trên google", "giá vàng hôm nay"):
            self.assertIsNone(paper_request(question, TODAY), question)


class ConferenceAnswerTest(unittest.TestCase):
    def test_a_named_conference(self):
        answer = conference_answer("SIGIR hạn nộp bài khi nào?", CONFERENCES, TODAY)
        self.assertIn("21/01/2027", answer)
        self.assertIn("còn 23 ngày", answer)
        self.assertNotIn("ICME", answer)

    def test_listing_by_rank_and_country(self):
        answer = conference_answer("hội nghị nào sắp hết hạn nộp?", CONFERENCES, TODAY)
        self.assertLess(answer.index("ICME"), answer.index("SIGIR"))
        self.assertNotIn("Old", answer)
        self.assertIn("SCI", conference_answer("các hội nghị ở Việt Nam còn hạn nộp", CONFERENCES, TODAY))
        self.assertNotIn("SIGIR", conference_answer("hội nghị hạng A nào sắp hết hạn", CONFERENCES, TODAY))

    def test_other_questions_are_left_to_the_model(self):
        for question in ("CVPR xếp hạng gì?", "tìm bài báo về hội nghị truyền hình", "giá vàng hôm nay",
                         "hộ chiếu sắp hết hạn thì làm sao", "hội nghị APEC có những nước nào",
                         "tin hội nghị SIGIR diễn ra ở đâu", "viết thư xin lùi deadline hội nghị"):
            self.assertEqual(conference_answer(question, CONFERENCES, TODAY), "", question)


if __name__ == "__main__":
    unittest.main()
