import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rerank import choose, keep_first, listing, picked

RESULTS = [{"title": f"Bài {i}", "url": f"https://a{i}.vn/x", "snippet": "có <em>chữ</em>"} for i in range(1, 6)]


class Model:
    def __init__(self, output):
        self.output = output

    def render(self, messages, tools):
        return messages[-1]["content"]

    def stream(self, prompt, max_tokens, adapter=True):
        if isinstance(self.output, Exception):
            raise self.output
        yield self.output


def order(output):
    chosen = choose(Model(output), "câu hỏi", RESULTS)
    return chosen and [int(r["title"][4:]) for r in chosen]


class Rerank(unittest.TestCase):
    def test_the_order_is_the_models(self):
        self.assertEqual(order("4, 2"), [4, 2])

    def test_none_fits_is_not_the_same_as_no_answer(self):
        self.assertEqual(order("0"), [])
        for output in ("", "không có bài nào", RuntimeError("model stopped")):
            self.assertIsNone(order(output), output)

    def test_repeats_and_extra_numbers(self):
        self.assertEqual(picked("3, 3, 77, 1, 2, 5", 5), [2, 0, 1])

    def test_the_best_hit_is_always_read(self):
        numbers = lambda chosen: [int(r["title"][4:]) for r in keep_first(RESULTS, [RESULTS[i - 1] for i in chosen])]
        self.assertEqual([numbers(c) for c in ([4, 2, 5], [2, 1], [1], [])], [[1, 4, 2], [1, 2], [1], [1]])

    def test_listing_has_no_markup(self):
        self.assertIn("1. Bài 1 (a1.vn)\n   có chữ", listing(RESULTS))


if __name__ == "__main__":
    unittest.main()
