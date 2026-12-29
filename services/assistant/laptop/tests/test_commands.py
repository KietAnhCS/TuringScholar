import datetime
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from commands import about_quote, and_play, calculate, is_order, matching_pages, page_about, same_wish, show_source, site_url, understand

NOW = datetime.datetime(2026, 12, 25, 9, 5)


def names(text):
    actions = understand(text, NOW)
    return None if actions is None else [a["name"] for a in actions]


class Commands(unittest.TestCase):
    def test_controls(self):
        for text, name in {
            "quay lại": "back", "Quay lại trang trước đi": "back", "bạn ơi quay lại giúp mình nhé": "back",
            "về trang chủ": "home", "tải lại trang": "reload", "mở tab mới": "new_tab", "đóng tab này": "close_tab",
            "cuộn xuống": "scroll_down", "kéo xuống nữa": "scroll_down", "cuộn lên": "scroll_up",
            "lên đầu trang": "scroll_top", "xuống cuối trang": "scroll_bottom", "phóng to lên": "zoom_in",
            "thu nhỏ lại": "zoom_out", "lưu trang này lại": "bookmark", "mở lịch sử": "history",
            "tạm dừng video": "media_pause", "sang tab tiếp theo": "next_tab", "mở cài đặt": "settings",
            "chữ nhỏ quá đọc không được": "zoom_in",
        }.items():
            self.assertEqual(names(text), [name], text)

    def test_sites(self):
        for text, url in {
            "mở youtube": "https://www.youtube.com/", "Vào Facebook đi.": "https://www.facebook.com/",
            "mở trang web tuổi trẻ": "https://tuoitre.vn/", "vào vnexpress.net": "https://vnexpress.net",
            "mở cho tôi gmail": "https://mail.google.com/",
            "tôi muốn xem báo thanh niên": "https://thanhnien.vn/",
        }.items():
            self.assertEqual(understand(text, NOW)[0]["args"]["url"], url, text)
        self.assertTrue(understand("mở github trong tab mới", NOW)[0]["args"]["new_tab"])
        self.assertIsNone(site_url("ngân hàng của tôi"))
        self.assertIsNone(site_url("javascript:alert(1)"))

    def test_search_on_a_site(self):
        for text in ("tìm nhạc trịnh trên youtube", "mở youtube rồi tìm nhạc trịnh", "lên youtube tìm nhạc trịnh"):
            actions = understand(text, NOW)
            self.assertEqual(len(actions), 1, text)
            self.assertIn("youtube.com/results?search_query=nh%E1%BA%A1c+tr%E1%BB%8Bnh", actions[0]["args"]["url"])

    def test_several_commands(self):
        self.assertEqual(names("mở vnexpress rồi cuộn xuống"), ["open_url", "scroll_down"])
        self.assertEqual(names("vào vnexpress và tóm tắt tin chính"), ["open_url", "read_page"])
        self.assertEqual(understand("mở kết quả thứ hai", NOW)[0]["args"], {"number": 2})
        self.assertEqual(understand("bấm vào bài nói về tỷ giá", NOW)[0]["args"], {"text": "tỷ giá"})
        self.assertEqual(understand("mở kết quả đầu tiên", NOW)[0]["args"], {"number": 1})

    def test_page(self):
        for text in ("tóm tắt trang này", "đọc bài này cho tôi", "trang này nói về gì", "dịch trang này sang tiếng Anh"):
            self.assertEqual(names(text), ["read_page"], text)

    def test_questions_are_left_to_the_model(self):
        for text in ("cách quay lại video trên iphone", "giá vàng hôm nay", "docker là gì", "viết email xin nghỉ phép",
                     "mở quán cà phê cần bao nhiêu vốn", "vì sao facebook bị lỗi", "tóm tắt truyện kiều",
                     "nhắc tôi họp lúc 3 giờ chiều mai", "xin chào", "mở ngân hàng của tôi", "tiki có uy tín không", "ấn độ có bao nhiêu dân", "nhấn mạnh điều này", "bấm huyệt chữa đau đầu"):
            self.assertIsNone(names(text), text)

    def test_orders_to_open_a_topic(self):
        for text, topic in {
            "vào trang web giá vàng hôm nay": "giá vàng hôm nay", "vào trang báo giá vàng hôm nay": "giá vàng hôm nay",
            "vào hẳn trang báo liên quan tới giá vàng hôm nay": "giá vàng hôm nay", "mở tin tức bóng đá ngày hôm nay": "tin tức bóng đá ngày hôm nay",
            "vào bài báo liên quan tới đô nan trăm": "đô nan trăm", "vào giá vàng hôm nay đi": "giá vàng hôm nay",
            "vô trang giá vàng hôm nay": "giá vàng hôm nay", "tao kêu vào trang giá vàng mà": "giá vàng", "sao không vào trang giá vàng đi": "giá vàng",
            "đưa tôi vào trang báo giá vàng": "giá vàng", "mở dùm tui trang giá vàng": "giá vàng", "vào lại trang giá vàng": "giá vàng",
        }.items():
            self.assertIsNone(understand(text, NOW), text)
            self.assertEqual((page_about(text) or [None])[0], topic, text)
        for text in ("giá vàng hôm nay", "vào mùa đông nên ăn gì", "vào ngày tết", "mở quán cà phê cần bao nhiêu vốn", "vào trang web nào để xem phim",
                     "mở trang này", "mở trang kia", "vào youtube bấm vào video bất kỳ", "vào trang web giá vàng rồi tóm tắt", "mở công ty ở Đà Nẵng", "vào wto năm nào", "vào nam ra bắc mất bao lâu",
                     "vào bếp nấu món ngon", "mở trang trại nuôi gà", "mở trang phục truyền thống", "mở bài gián tiếp tả cây bàng", "mở tin nhắn bị thu hồi thế nào"):
            self.assertIsNone(page_about(text), text)

    def test_the_page_just_named(self):
        for text in ("vào trang báo bạn đang nói đó đi", "vào bài đó", "mở nó", "vào trang đó đi", "mở link đó", "mở bài đó lên", "mở nó ra đi"):
            self.assertEqual(understand(text, NOW)[0]["args"], {"which": "that"}, text)
        for text in ("mở cái khác", "không phải cái đó, cái kia", "bài khác đi", "mở bài kế tiếp"):
            self.assertEqual(understand(text, NOW)[0]["args"], {"which": "other"}, text)

    def test_a_site_may_be_described(self):
        for text, host in {"mở trang mua sắm shopee giúp mình cái": "shopee.vn", "qua báo tuổi trẻ xem": "tuoitre.vn", "vào mạng xã hội facebook": "facebook.com"}.items():
            self.assertIn(host, understand(text, NOW)[0]["args"]["url"], text)

    def test_playing_is_not_searching(self):
        self.assertEqual(names("mở youtube rồi phát video"), ["open_url", "media_play"])
        self.assertIn("results", understand("mở youtube rồi phát sơn tùng", NOW)[0]["args"]["url"])

    def test_show_the_source(self):
        ask = "giá vàng sjc hôm nay nhiêu tiền còn vàng nhẫn bao nhiêu tiền vào đúng trang web đó vào higline giúp tôi"
        self.assertEqual(show_source(ask), ("giá vàng sjc hôm nay nhiêu tiền còn vàng nhẫn bao nhiêu tiền", ""))
        for said, about in (("vào trang web đó đi và cho tôi coi chỗ nào hiline đúng chỗ đó cho tôi", ""),
                            ("vào trang web và hightlight", ""), ("mở bài đó rồi tô sáng giá vàng nhẫn", "giá vàng nhẫn"),
                            ("highlight giúp t", ""), ("tô đậm chỗ đó đi", ""), ("hai lai cho tao", "")):
            self.assertEqual(show_source(said), ("", about), said)
        for said in ("highlight là gì", "xem highlight trận MU", "vào trang web đó", "giá vàng hôm nay bao nhiêu", "cách highlight trong word",
                     "đánh dấu trang này", "vào youtube", "vào trang web giá vàng hôm nay"):
            self.assertIsNone(show_source(said), said)

    def test_a_question_before_the_source(self):
        for said, question in (("cho tôi biết giá vàng hôm nay và vào đúng trang web đó higline giúp tôi", "cho tôi biết giá vàng hôm nay"),
                               ("cho tôi biết giá vàng hôm nay là bao nhiêu sjc bao nhiêu tiền rồi sau đó vào trang web đó hily giúp tôi",
                                "cho tôi biết giá vàng hôm nay là bao nhiêu sjc bao nhiêu tiền"),
                               ("tìm trang web có liên quan tới donald trump và dài trang web đó higline giúp tôi", "tìm trang web có liên quan tới donald trump"),
                               ("tìm trang web có liên quan tới donald trump và vào trang web đó highlight giúp tôi", "tìm trang web có liên quan tới donald trump")):
            self.assertEqual(show_source(said), (question, ""), said)

    def test_work_on_the_quoted_passage(self):
        self.assertIn("tiếng anh", about_quote("dịch cái phần higline đó chuyển sang tiếng anh giúp tôi"))
        self.assertIsNone(about_quote("dịch trang này sang tiếng anh"))
        self.assertIsNone(about_quote("highlight chỗ đó"))

    def test_videos(self):
        for text, n in (("video thứ hai á", 2), ("vào video đi", 1), ("mở video đầu tiên", 1), ("bấm vào video số 3", 3)):
            self.assertEqual(understand(text, NOW)[0]["args"], {"number": n}, text)
        self.assertEqual(names("bật bài hồng nhan của jack"), ["open_url", "open_video"])
        self.assertEqual(names("mở youtube rồi bật hồng nhan"), ["open_url", "open_video"])
        self.assertEqual(names("tìm nhạc trịnh trên youtube"), ["open_url"])
        for text, rate in (("phát nhanh lên gấp hai lần", 2), ("tua nhanh gấp đôi", 2), ("phát tốc độ bình thường", 1), ("phát nhanh lên", 1.5)):
            self.assertEqual(understand(text, NOW)[0]["args"], {"rate": rate}, text)
        for text in ("video này nói gì", "bật bài báo đó", "xem gì hôm nay"):
            self.assertNotIn("open_video", names(text) or [], text)

    def test_a_complaint_repeats_the_wish(self):
        before = ["giá vàng sjc", "vào trang web đó và highlight"]
        self.assertEqual(same_wish("mày không hiểu tao nói hả tao nói là đúng miếng vàng đó luôn á", before), "miếng vàng")
        self.assertIsNone(same_wish("mày không hiểu tao nói hả", ["giá vàng sjc"]))
        self.assertIsNone(same_wish("giá vàng nhẫn bao nhiêu", before))

    def test_clear_orders(self):
        for text in ("mở vnexpress cho má", "đóng cái tab này giùm", "kéo xuống miết đi", "vào youtube bấm vào video bất kỳ", "mở trang của ngân hàng"):
            self.assertTrue(is_order(text), text)
        for text in ("cách mở tab ẩn danh", "đừng mở tab mới", "mở quán cà phê", "vào mùa đông nên ăn gì", "mở trang trại nuôi gà", "facebook là gì",
                     "vào youtube kiếm tiền được không", "mở bài gián tiếp tả cây bàng", "kéo co là gì"):
            self.assertFalse(is_order(text), text)

    def test_matching_pages(self):
        results = [{"title": "Vàng miếng còn 172 triệu"}, {"title": "Bóng đá Việt Nam thắng"}, {"title": "Giá vàng hôm nay 24-12"}]
        self.assertEqual(matching_pages("giá vàng hôm nay", results), [results[2]])
        self.assertEqual(matching_pages("tin tức bóng đá ngày hôm nay", results), [results[1]])
        self.assertEqual(matching_pages("đô nan trăm", results), [])
        self.assertEqual(matching_pages("tin tức hôm nay", results), [])

    def test_time_and_sums(self):
        self.assertIn("09 giờ 05", understand("mấy giờ rồi", NOW)[0]["say"])
        self.assertIn("thứ Sáu, ngày 25", understand("hôm nay là thứ mấy", NOW)[0]["say"])
        self.assertEqual(calculate("12 x (3 + 4)"), "84")
        self.assertEqual(calculate("1.500.000 / 3"), "500.000")
        self.assertIn("37,5", understand("tính 75 chia 2 bằng mấy", NOW)[0]["say"])
        for bad in ("9**9**9", "1/0", "2026", "__import__"):
            self.assertIsNone(calculate(bad), bad)

    def test_timer(self):
        self.assertEqual(understand("hẹn giờ 10 phút", NOW)[0]["args"], {"seconds": 600, "label": ""})
        self.assertEqual(understand("nhắc tôi tắt bếp sau mười lăm phút", NOW)[0]["args"], {"seconds": 900, "label": "tắt bếp"})
        self.assertEqual(understand("nhắc tôi sau 2 tiếng nữa uống thuốc", NOW)[0]["args"], {"seconds": 7200, "label": "uống thuốc"})


if __name__ == "__main__":
    unittest.main()
