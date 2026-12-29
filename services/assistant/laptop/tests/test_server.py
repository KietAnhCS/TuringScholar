"""The HTTP side with a stand-in model: who may call, and what is logged."""
import datetime
import json
import sys
import tempfile
import threading
import unittest
import urllib.error
import urllib.request
from http.server import HTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import search_server
import turnlog

CALL = "<tool_call>\n<function=web_search>\n<parameter=query>\ngiá vàng\n</parameter>\n</function>\n</tool_call>"


class Words:
    eos_token = ""

    def __call__(self, text, **_):
        return {"input_ids": text.split()}

    def decode(self, words):
        return " ".join(words)


class Model:
    tok = Words()
    fast = True
    thinking = False

    def render(self, messages, tools):
        return "ROUTE" if tools else "WRITE"

    def stream(self, prompt, max_tokens, adapter=True, special=False):
        yield CALL if prompt == "ROUTE" else "2" if max_tokens == 16 else "Vàng tăng lên 135 triệu đồng một lượng. "


def pages(query, size=5, filters=None):
    return [{"title": f"Giá vàng {i}", "url": f"https://a{i}.vn/", "snippet": "135 triệu"} for i in range(1, 4)]


class Server(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        search_server.web_search = pages
        search_server.web_candidates = pages
        search_server.read_results = lambda query, results: ["135 triệu đồng một lượng"] * 3
        search_server.Handler.backend = Model()
        search_server.Handler.log_message = lambda *_: None
        cls.server = HTTPServer(("127.0.0.1", 0), search_server.Handler)
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        search_server.Turn = lambda data: turnlog.Turn(data, self.folder)

    def ask(self, origin=None, **data):
        headers = {"Origin": origin} if origin else {}
        request = urllib.request.Request(f"http://127.0.0.1:{self.server.server_port}/chat/stream", json.dumps(data).encode(), headers)
        with urllib.request.urlopen(request, timeout=10) as response:
            return [json.loads(line) for line in response]

    def logged(self):
        return [json.loads(line) for path in self.folder.glob("*.jsonl") for line in path.read_text("utf-8").splitlines()]

    def test_only_the_app_may_call(self):
        for origin in ("null", "file://", "https://evil.example", "http://localhost:5174"):
            with self.assertRaises(urllib.error.HTTPError, msg=origin) as caught:
                self.ask(origin, text="giá vàng")
            self.assertEqual(caught.exception.code, 403)
            caught.exception.close()
        for origin in ("http://localhost:5173", "http://tauri.localhost", "tauri://localhost", None):
            self.assertEqual(self.ask(origin, text="giá vàng thế nào")[-1]["type"], "reply", origin)

    def test_a_turn_is_logged_but_not_sent(self):
        events = self.ask(text="giá vàng thế nào")
        self.assertNotIn("trace", [e["type"] for e in events])
        [row] = self.logged()
        self.assertEqual(row["question"], "giá vàng thế nào")
        self.assertEqual(row["results"][:2], ["https://a1.vn/", "https://a2.vn/"])  # the best hit, then the model's pick
        self.assertIn("135", row["reply"])
        self.assertEqual([name for name, _ in row["steps"]], ["thinking", "searching", "reading", "writing"])
        self.assertEqual(len(row["detail"][1]["found"]), 3)

    def test_private_turns_and_page_text_are_not_logged(self):
        self.ask(text="giá vàng thế nào", private=True)
        self.assertEqual(self.logged(), [])
        self.ask(text="tóm tắt", page={"title": "t", "url": "https://x.vn", "text": "bí mật " * 20})
        [row] = self.logged()
        self.assertIn("135", row["reply"])
        self.assertEqual(row["page_chars"], 140)
        self.assertNotIn("bí mật", json.dumps(row, ensure_ascii=False))

    def test_a_report_is_read_aloud_without_the_model(self):
        search_server.Handler.speaker = staticmethod(lambda text, voice: iter([text.encode(), b"2"]))
        self.addCleanup(setattr, search_server.Handler, "speaker", None)
        events = self.ask(text="Đã mở YouTube.", mode="speak", speak=True)
        self.assertLessEqual({e["type"] for e in events}, {"stage", "audio"})
        self.assertEqual([e["type"] for e in events].count("audio"), 2)
        self.assertEqual(self.logged(), [])

    def test_old_files_are_deleted(self):
        today = datetime.date.today()
        for days in (0, 7, 8):
            (self.folder / f"{today - datetime.timedelta(days=days)}.jsonl").touch()
        turnlog.forget_old(self.folder)
        self.assertEqual(len(list(self.folder.iterdir())), 2)


if __name__ == "__main__":
    unittest.main()
