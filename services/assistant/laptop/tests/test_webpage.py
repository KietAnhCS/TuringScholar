import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from webpage import paragraphs, passages, public_host, relevant


def page(title):
    return {"title": title, "snippet": ""}


class WebPage(unittest.TestCase):
    def test_keeps_article_text_only(self):
        html = ("<nav><p>Trang chủ Thời sự Thế giới Kinh doanh Giải trí Thể thao</p></nav><script>var a='x'.repeat(99)</script>"
                "<article><p>Giá vàng miếng SJC sáng 25/12 tăng <b>1 triệu đồng</b> mỗi lượng.</p><p>Ngắn</p></article>")
        self.assertEqual(paragraphs(html), ["Giá vàng miếng SJC sáng 25/12 tăng 1 triệu đồng mỗi lượng."])

    def test_relevance(self):
        for query, title, keep in [
            ("giá vàng hôm nay", "Giá vàng hôm nay 24/12", True), ("Docker là gì", "Ngành Quốc tế học là gì", False),
            ("thời tiết Nha Trang cuối tuần này", "Ca sĩ Đoan Trang mặc đẹp cuối tuần này bất chấp thời tiết", False),
            ("cách nấu phở bò tại nhà", "Bố chồng sang nhà chê tôi nấu dở", False),
            ("bóng đá Việt Nam mới nhất", "Tin bóng đá Việt Nam", True),
        ]:
            self.assertEqual(bool(relevant(query, [page(title)])), keep, query)

    def test_picks_the_matching_paragraph(self):
        lines = ["Mở đầu của bài viết.", "Đoạn hai."] + ["Chuyện khác không liên quan gì cả."] * 30 + ["Vàng nhẫn ở mức 130 triệu đồng."]
        self.assertIn("130 triệu", passages("giá vàng nhẫn", lines, 200))

    def test_never_reads_private_addresses(self):
        for url in ("http://127.0.0.1:8090/voices", "http://localhost/", "file:///C:/x", "http://192.168.1.1/", "http://169.254.169.254/"):
            self.assertFalse(public_host(url), url)


if __name__ == "__main__":
    unittest.main()
