"""Nothing invented reaches the page: the whole path of a question with a stand-in model."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import search_server as S

ARTICLE = {"title": "Đại hội Hội Nhà báo", "url": "https://baochinh.vn/1", "snippet": "Ông Lê Quốc Minh làm chủ tịch Hội Nhà báo", "similarity": 0.7}
TEXT = "Ông Lê Quốc Minh tiếp tục làm chủ tịch Hội Nhà báo Việt Nam với 51 phiếu."


class Model:
    fast, thinking = True, False

    def __init__(self, route="", choice="1", answers=(), keywords="hội nhà báo chủ tịch"):
        self.route, self.choice, self.answers, self.words = route, choice, list(answers), keywords

    def render(self, messages, tools):
        return "ROUTE" if tools else messages[0]["content"]

    def stream(self, prompt, max_tokens, adapter=True, special=False):
        if prompt == "ROUTE":
            yield self.route
        elif max_tokens == 16:
            yield self.choice
        elif max_tokens == 32:
            yield self.words
        else:
            yield from self.answers.pop(0).split("|")


class Lookup(unittest.TestCase):
    def setUp(self):
        self.searches = []
        for name in ("web_search", "web_candidates", "read_results"):
            self.addCleanup(setattr, S, name, getattr(S, name))
        S.web_candidates = lambda query: S.web_search(query)

        def search(query, size=5, filters=None):
            if "sort" not in (filters or {}):  # the list shown under the answer is not another attempt
                self.searches.append(query)
            return [ARTICLE]
        S.web_search = search
        S.read_results = lambda query, results: [TEXT] * len(results)

    def ask(self, question, model, history=(), tab=None, state=None):
        events = list(S.chat(model, list(history), question, question, tab, state))
        shown = "".join(e["text"] for e in events if e["type"] in ("delta", "say"))
        return events[-1].get("reply"), shown, events

    def test_a_paper_question_is_searched_with_what_its_words_ask(self):
        asked = []
        S.web_search = lambda query, size=5, filters=None: asked.append((query, filters)) or [ARTICLE]
        reply, _, events = self.ask("tìm bài báo Q1 có pdf về YOLO", Model())
        shown = {"sort": "rank", "kind": "paper", "minTier": 7, "rank": "Q1", "pdf": "true"}
        self.assertEqual(asked, [("YOLO", shown)])
        [listed] = [e for e in events if e["type"] == "results"]
        self.assertEqual((listed["query"], listed["filters"]), ("YOLO", shown))
        self.assertEqual(reply, "Bài báo về **YOLO** (hạng Q1, có PDF):")

    def test_a_question_about_what_papers_say_is_still_answered(self):
        model = Model(answers=["Ông Lê Quốc Minh làm chủ tịch Hội Nhà báo Việt Nam."])
        reply, _, _ = self.ask("nghiên cứu về YOLO cho thấy gì, nó nhanh ra sao", model)
        self.assertEqual(model.answers, [])

    def test_a_deadline_is_read_from_the_list_without_the_model(self):
        self.addCleanup(setattr, S, "conference_list", S.conference_list)
        S.conference_list = lambda: [{"name": "SIGIR 2099", "acronym": "SIGIR", "year": 2099, "rank": "A*",
                                      "deadline": "2099-01-21", "link": "https://sigir.org"}]
        reply, _, events = self.ask("SIGIR hạn nộp khi nào?", None)
        self.assertIn("21/01/2099", reply)
        self.assertEqual(self.searches, [])

    def test_an_order_is_carried_out(self):
        call = "<tool_call>\n<function=web_search>\n<parameter=query>\n{}\n</parameter>\n</function>\n</tool_call>"
        opened = lambda events: [e["args"]["url"] for e in events if e["type"] == "action"]
        _, _, events = self.ask("vào trang báo đại hội hội nhà báo", Model())
        self.assertEqual(opened(events), [ARTICLE["url"]])
        # Misheard: the model's own spelling is tried, then Google. Never just a list.
        _, _, events = self.ask("vào bài báo về đô nan trăm", Model(call.format("Donald Trump")))
        self.assertEqual(opened(events), ["https://www.google.com/search?q=Donald+Trump"])

    def test_the_source_is_shown_where_it_was_quoted(self):
        state = {"named": [ARTICLE], "list": [], "opened": [], "cited": [ARTICLE]}
        actions = lambda events: [(e["name"], e["args"]) for e in events if e["type"] == "action"]
        _, _, events = self.ask("vào trang web đó đi và cho tôi coi chỗ nào hiline đúng chỗ đó cho tôi", Model(), state=state)
        self.assertEqual(actions(events), [("show_source", {"about": ""})])
        # Said again, annoyed: the same thing, not a scroll.
        earlier = [{"role": "user", "content": "vào trang web đó và highlight"}, {"role": "assistant", "content": "Đã mở."}]
        _, _, events = self.ask("mày không hiểu tao nói hả tao nói là đúng miếng vàng đó", Model(), earlier, state=state)
        self.assertEqual(actions(events), [("show_source", {"about": "miếng vàng"})])
        # Nothing quoted yet: say so, open nothing.
        reply, _, events = self.ask("highlight giúp t", Model(), state={**state, "cited": []})
        self.assertEqual(actions(events), [])
        self.assertIn("chưa trích", reply)

    def test_a_question_with_the_source_is_answered_first(self):
        call = "<tool_call>\n<function=web_search>\n<parameter=query>\nchủ tịch hội nhà báo\n</parameter>\n</function>\n</tool_call>"
        model = Model(call, answers=["Ông Lê Quốc Minh làm chủ tịch Hội Nhà báo Việt Nam."])
        reply, _, events = self.ask("chủ tịch hội nhà báo là ai vào đúng trang web đó highlight giúp tôi", model)
        self.assertIn("Lê Quốc Minh", reply)
        self.assertEqual(events[-1]["then"]["name"], "show_source")

    def test_that_site_is_the_article_not_its_front_page(self):
        call = "<tool_call>\n<function=open_website>\n<parameter=name>\nbaochinh.vn\n</parameter>\n</function>\n</tool_call>"
        state = {"named": [ARTICLE], "list": [], "opened": [], "cited": [ARTICLE]}
        _, _, events = self.ask("dẫn tao tới cái trang web đó coi thử xem sao", Model(call), state=state)
        self.assertEqual([e["args"]["url"] for e in events if e["type"] == "action"], [ARTICLE["url"]])

    def test_a_page_that_fails_has_a_successor(self):
        S.web_search = lambda query, size=5, filters=None: [ARTICLE, {**ARTICLE, "url": "https://b.vn/2"}]
        _, _, events = self.ask("vào trang báo đại hội hội nhà báo", Model())
        [action] = [e for e in events if e["type"] == "action"]
        self.assertEqual([o["url"].split("/")[2] for o in action["args"]["others"]], ["b.vn", "www.google.com"])
        self.assertNotIn("reply", [e["type"] for e in events])  # nobody knows yet whether it worked

    def test_that_page_is_the_one_talked_about(self):
        second, third = ({"title": f"Bài {n}", "url": f"https://b.vn/{n}"} for n in (2, 3))
        state = {"named": [second], "list": [ARTICLE, second, third], "opened": [second["url"]]}
        opened = lambda question, state: [e["args"]["url"] for e in self.ask(question, Model(), state=state)[2] if e["type"] == "action"]
        self.assertEqual(opened("vào trang báo bạn đang nói đó đi", state), [second["url"]])
        self.assertEqual(opened("mở cái thứ ba", state), [third["url"]])
        self.assertEqual(opened("mở cái cuối", state), [third["url"]])
        self.assertEqual(opened("mở cái khác", state), [ARTICLE["url"]])
        # The last search found nothing: an older list must not come back to life.
        nothing = {"named": [], "list": [], "opened": []}
        self.assertEqual(opened("mở cái thứ hai", nothing), [])
        self.assertEqual(self.ask("mở bài đó", Model(), state=nothing)[0], "Bạn muốn mở bài nào?")
        _, _, events = self.ask("mở báo tuổi trẻ rồi bấm vào bài đầu tiên", Model(), state=state)
        self.assertEqual([e["name"] for e in events], ["open_url", "tell"])

    def test_an_order_never_ends_in_an_answer(self):
        close = "browser_control>\n<parameter=action>\nclose_tab\n</parameter>\n</function>\n</tool_call>"

        class Stubborn(Model):
            def stream(self, prompt, max_tokens, **k):
                yield close if prompt.endswith("<function=") else "Mình không thể đóng tab giúp bạn."

        tab = {"url": "https://a.vn/", "title": "A"}
        _, _, events = self.ask("đóng cái tab này giùm", Stubborn(), tab=tab)
        self.assertEqual([e["name"] for e in events if e["type"] == "action"], ["close_tab"])
        close = "?"
        reply, _, events = self.ask("đóng cái tab này giùm", Stubborn(), tab=tab)
        self.assertTrue(events[-1]["asking"])
        self.assertIn("nói rõ", reply)
        # Not surely an order, but the model claims it cannot do what it has a tool for.
        close = "browser_control>\n<parameter=action>\nzoom_in\n</parameter>\n</function>\n</tool_call>"

        class Refusing(Stubborn):
            def stream(self, prompt, max_tokens, **k):
                yield close if prompt.endswith("<function=") else "Mình không thể trực tiếp thay đổi kích thước chữ trên trình duyệt của bạn."

        _, shown, events = self.ask("mắt mình kém, làm chữ to hơn được không", Refusing(), tab=tab)
        self.assertEqual(([e["name"] for e in events if e["type"] == "action"], shown), (["zoom_in"], ""))

    def test_the_model_may_call_an_action_by_its_name(self):
        for form in ("<function=close_tab>\n</function>", "<function=browser_control>\n<parameter=action>\nclose_tab\n</parameter>\n</function>"):
            _, _, events = self.ask("đóng cái tab này giùm", Model(f"<tool_call>\n{form}\n</tool_call>"), tab={"url": "https://a.vn/", "title": "A"})
            self.assertEqual([e["name"] for e in events if e["type"] == "action"], ["close_tab"])

    def test_the_past_is_not_always_the_browsing_history(self):
        model = lambda: Model("<tool_call>\n<function=history>\n</function>\n</tool_call>", choice="0", answers=["Mình không biết chuyện đó."])
        names = lambda q: [e["name"] for e in self.ask(q, model())[2] if e["type"] == "action"]
        self.assertEqual(names("mấy trang hôm qua mình xem ở đâu"), ["history"])
        self.assertEqual(names("Hôm qua mẹ mình gọi điện nói gì?"), [])

    def test_small_talk_does_not_claim_actions(self):
        reply, shown, _ = self.ask("xin chào bạn nhé", Model("Chào bạn.", answers=["Chào bạn. Mình đã mở trang YouTube cho bạn rồi nhé. Chúc bạn vui."]))
        self.assertNotIn("đã mở", shown + reply)
        self.assertIn("Chúc bạn vui", reply)

    def test_no_claim_of_an_action_that_did_not_happen(self):
        model = Model(answers=["Mình đã mở trang Hội Nhà báo."])
        _, shown, _ = self.ask("ai làm chủ tịch hội?", model)
        self.assertNotIn("đã mở", shown)

    def test_a_guess_becomes_a_search(self):
        model = Model("Chủ tịch là ông Nguyễn Văn Hưởng.", answers=["Ông Lê Quốc Minh làm chủ tịch Hội Nhà báo Việt Nam."])
        reply, shown, _ = self.ask("ai làm chủ tịch hội?", model)
        self.assertEqual(self.searches, ["hội nhà báo chủ tịch"])
        self.assertIn("Lê Quốc Minh", reply)
        self.assertNotIn("Hưởng", shown)

    def test_every_mark_has_its_passage_and_is_not_read_aloud(self):
        model = Model(answers=["Ông Lê Quốc Minh làm chủ tịch Hội Nhà báo Việt Nam [7]. |Ông Minh nhận 51 phiếu bầu tại đại hội lần này. "])
        reply, _, events = self.ask("ai làm chủ tịch hội?", model)
        cited = [c for e in events if e["type"] == "cite" for c in e["citations"]]
        self.assertEqual(reply.count("[1]"), len(cited))
        self.assertNotIn("[7]", reply)
        self.assertEqual((cited[0]["url"], cited[0]["quote"]), (ARTICLE["url"], TEXT))
        self.assertNotIn("[", "".join(e["text"] for e in events if e["type"] == "say"))

    def test_a_mark_waits_for_the_end_of_the_sentence(self):
        reply, _, events = self.ask("ai làm chủ tịch hội?", Model(answers=["Người giữ chức chủ tịch Hội Nhà báo Việt Nam: ông Lê Quốc Minh. "]))
        self.assertEqual(reply, "Người giữ chức chủ tịch Hội Nhà báo Việt Nam: ông Lê Quốc Minh. [1]")
        self.assertEqual(sum(len(e["citations"]) for e in events if e["type"] == "cite"), 1)

    def test_an_invented_sentence_is_never_shown(self):
        model = Model(answers=["Ông Lê Quốc Minh làm chủ tịch Hội Nhà báo Việt Nam. |Phó chủ tịch là ông Nguyễn Văn Hưởng với 40 phiếu."])
        reply, shown, _ = self.ask("ai làm chủ tịch hội?", model)
        self.assertEqual(reply, "Ông Lê Quốc Minh làm chủ tịch Hội Nhà báo Việt Nam. [1]")
        self.assertNotIn("Hưởng", shown)

    def test_a_wrong_opening_is_written_again(self):
        model = Model(answers=["Chủ tịch là ông Nguyễn Văn Hưởng, theo báo Chính. |Các ông khác cũng vậy.", "Ông Lê Quốc Minh làm chủ tịch."])
        reply, shown, _ = self.ask("ai làm chủ tịch hội?", model)
        self.assertEqual(reply, "Ông Lê Quốc Minh làm chủ tịch. [1]")
        self.assertNotIn("Các ông khác", shown)

    def test_no_article_means_no_answer(self):
        for model in (Model(answers=["KHÔNG| THẤY", "Ông Trần Văn Bịa, 90 phiếu.", "Ông Trần Văn Bịa, 90 phiếu."], keywords="từ khác"),
                      Model(answers=["Theo trang báo, mình không thấy thông tin về việc này."] * 2, keywords="từ khác")):
            reply, shown, _ = self.ask("ai làm chủ tịch hội?", model)
            self.assertIn("không đoán", reply)
            self.assertEqual(shown, "")

    def test_the_best_hit_is_read_even_when_the_model_chooses_others(self):
        other = {**ARTICLE, "title": "Bài khác", "url": "https://b.vn/2"}
        S.web_search = lambda query, size=5, filters=None: [ARTICLE, other]
        _, _, events = self.ask("ai làm chủ tịch hội?", Model(choice="2", answers=["Ông Lê Quốc Minh làm chủ tịch."]))
        [kept] = [e["kept"] for e in events if "kept" in e]
        self.assertEqual(kept, [ARTICLE["url"], other["url"]])

    def test_a_best_hit_that_was_turned_down_is_read_last(self):
        reply, _, events = self.ask("Hội Nhà báo có ai làm chủ tịch?", Model(choice="0", answers=["Ông Lê Quốc Minh làm chủ tịch."], keywords="từ khác"))
        self.assertIn("Lê Quốc Minh", reply)
        self.assertEqual([[r["url"] for r in e["results"]] for e in events if e["type"] == "results"], [[ARTICLE["url"]]])

    def test_it_must_be_about_the_question(self):
        # No answers are prepared: asking the model to write would fail.
        for question, words in (("Ai làm chủ tịch Hội Nhà báo năm 2034?", "chủ tịch 2034"), ("ai là người đứng đầu hội này?", "chủ tịch Hội Zorblax"),
                                ("ai là người đứng đầu hội này?", "cầu thủ bóng đá giỏi")):
            reply, shown, events = self.ask(question, Model(choice="0", keywords=words))
            self.assertIn("chưa có thông tin", reply)
            self.assertEqual((shown, [e["results"] for e in events if e["type"] == "results"]), ("", [[]]))

    def test_a_turned_down_article_without_the_answer_is_not_shown(self):
        reply, _, events = self.ask("ai làm chủ tịch hội?", Model(choice="0", answers=["KHÔNG THẤY"]))
        self.assertIn("chưa có thông tin", reply)
        self.assertEqual([e["results"] for e in events if e["type"] == "results"], [[]])

    def test_not_there_may_name_the_site(self):
        self.assertTrue(S.NOT_THERE.match("Theo trang tuyensinhso.vn, mình không thấy thông tin này."))
        self.assertFalse(S.NOT_THERE.match("Giá là 5 triệu. Mình không thấy bài nào khác."))

    def test_a_second_search_can_find_it(self):
        words = iter(["một", "hai"])
        model = Model(answers=["KHÔNG THẤY", "Ông Lê Quốc Minh làm chủ tịch."])
        plain = model.stream
        model.stream = lambda prompt, n, **k: (w for w in [next(words)]) if n == 32 else plain(prompt, n, **k)
        reply, _, _ = self.ask("ai làm chủ tịch hội?", model)
        self.assertEqual(self.searches, ["một", "hai"])
        self.assertIn("Lê Quốc Minh", reply)

    def test_talk_and_writing_are_not_searched(self):
        for question in ("xin chào bạn nhé", "viết giúp mình một lời chúc sinh nhật"):
            reply, _, _ = self.ask(question, Model("Chào bạn, mình đây.", answers=["Chào bạn."]))
            self.assertEqual((reply, self.searches), ("Chào bạn.", []))

    def test_commands_on_the_open_site(self):
        tab = {"url": "https://www.youtube.com/", "title": "YouTube"}
        _, _, events = self.ask("tìm nhạc bolero trên đó", Model(), tab=tab)
        self.assertIn("youtube.com/results", str(events))
        _, _, events = self.ask("mở cái thứ ba", Model())
        self.assertIn("3", str(events[0]["args"]))


if __name__ == "__main__":
    unittest.main()
