"""The papers that are off the topic are dropped, and what is said about the rest comes from their abstracts."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import judge
import search_server as S

PAPER = {"title": "V-Net for Medical Image Segmentation", "url": "https://arxiv.org/abs/1", "snippet": "",
         "summary": "We propose V-Net, a volumetric network for prostate MRI segmentation.",
         "info": {"kind": "paper"}, "publishedAt": "2016-06-15"}


class Model:
    fast = True

    def __init__(self, *outputs):
        self.outputs = list(outputs)

    def render(self, messages, tools):
        return messages[-1]["content"]

    def stream(self, prompt, max_tokens, adapter=True, special=False):
        yield self.outputs.pop(0)


class Judge(unittest.TestCase):
    def test_every_batch_is_judged_and_numbered_over_the_whole_list(self):
        papers = [{"title": str(n), "abstract": ""} for n in range(12)]
        self.assertEqual(judge.on_topic(Model("2, 4, 99", "1"), "q", papers), [1, 3, 10])
        self.assertEqual(judge.on_topic(Model("0"), "q", papers[:3]), [])

    def test_talk_instead_of_numbers_is_not_a_verdict(self):
        with self.assertRaises(ValueError):
            judge.on_topic(Model("Bài 1 và bài 2 đều hay"), "q", [{"title": "a"}])

    def test_a_query_is_one_line_of_english(self):
        self.assertEqual(judge.english(Model('"computer vision healthcare"\nmore'), "thị giác máy tính y tế"),
                         "computer vision healthcare")
        self.assertEqual(judge.english(Model("thị giác máy tính"), "q"), "")


class ListedPapers(unittest.TestCase):
    def setUp(self):
        self.addCleanup(setattr, S, "web_search", S.web_search)

    def run_list(self, found, model):
        S.web_search = lambda query, size=5, filters=None: found(filters)
        events = list(S.list_papers(model, "computer vision healthcare", {"kind": "paper"}))
        return events, events[-1]["reply"]

    def test_a_line_about_a_paper_is_checked_against_its_abstract(self):
        model = Model("Bài này đề xuất mạng V-Net để phân đoạn ảnh MRI tuyến tiền liệt. Bài này đạt độ chính xác 99,9 phần trăm trên ImageNet.")
        events, reply = self.run_list(lambda filters: S.Found([PAPER]), model)
        self.assertIn("V-Net", reply)
        self.assertNotIn("ImageNet", reply)
        self.assertEqual([e["type"] for e in events][:3], ["stage", "results", "delta"])

    def test_nothing_on_the_topic_is_said_and_the_nearest_are_only_called_near(self):
        def found(filters):
            empty = S.Found()
            empty.topic_check = "none"
            return empty if filters["sort"] == "rank" else S.Found([PAPER])
        events, reply = self.run_list(found, Model())
        [listed] = [e for e in events if e["type"] == "results"]
        self.assertEqual((listed["filters"]["sort"], len(listed["results"])), ("relevance", 1))
        self.assertIn("chưa thấy bài nào", reply)


if __name__ == "__main__":
    unittest.main()
