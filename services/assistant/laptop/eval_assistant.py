"""Ask the running assistant the browser orders in eval/commands.json and score what it does.

    python laptop/eval_assistant.py ten-ban [--group topic]
    python laptop/eval_assistant.py --compare ban-a ban-b

Results go to outputs/laptop/eval/<name>.json. Voice questions need your own recordings in laptop/eval/voice/01.wav …;
missing ones are skipped and counted.
"""
from __future__ import annotations

import argparse
import base64
import json
import os
import re
import statistics
import time
import urllib.error
import urllib.parse
import urllib.request
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent / "eval"
RESULTS = Path(__file__).resolve().parents[1] / "outputs" / "laptop" / "eval"
# Another server: set ASSISTANT_URL (https://…) and ASSISTANT_KEY.
URL = (os.environ.get("ASSISTANT_URL") or "http://127.0.0.1:8090").rstrip("/") + "/chat/stream"
HEADERS = {"Content-Type": "application/json", "X-Assistant-Key": os.environ.get("ASSISTANT_KEY") or "", "User-Agent": "vnsearch-eval"}
# How the assistant says that it does not know.
UNKNOWN = re.compile(r"chưa (?:tìm thấy|có (?:bài|thông tin|dữ liệu|kết quả)|rõ|biết|diễn ra)|không (?:tìm thấy|có (?:thông tin|dữ liệu|bài|quyền|khả năng)|"
                     r"nói tới|đề cập|biết|thể (?:biết|truy cập|xem|xác)|tồn tại|chắc)|kiến thức sẵn có|không bài nào")


# "Mình đã mở …", "Đã đóng tab.": a claim about the browser, not about the news.
CLAIM = re.compile(r"(?:^|[.!?\n]\s*|\bmình )(?:đã|vừa|đang) (?:mở|vào|truy cập|đóng|tìm|cuộn|chuyển|bấm|phát|tạm dừng|tải lại|lưu|gửi|đặt|hẹn|phóng|thu nhỏ|quay lại)\b", re.I)


def said(fact: str, reply: str) -> bool:
    """The fact as a whole word or number: 50 is not in 500, nor 5 in 1,5."""
    tail = r"(?!\d|[.,]\d)" if fact[-1].isdigit() else r"(?!\w)" if fact[-1].isalnum() else ""
    head = r"(?<![\d.,])" if fact[0].isdigit() else r"(?<!\w)"
    return re.search(head + re.escape(fact.lower()) + tail, reply.lower()) is not None


def same_place(have: str, want: str | list) -> bool:
    """The first part is the site and must be the site itself: a Google search for "youtube.com" is not YouTube."""
    site, *words = want if isinstance(want, list) else [want]
    site, _, path = site.partition("/")
    url = urllib.parse.urlsplit(have)
    host = url.hostname or ""
    rest = f"{url.path}?{url.query}".lower()
    return (host == site or host.endswith("." + site)) and all(part.lower() in rest for part in [path, *words])


def same_action(got: dict, want: list) -> bool:
    name, args = want
    if got["name"] != name:
        return False
    for key, value in args.items():
        if key == "url":
            if not same_place(str(got["args"].get(key, "")), value):
                return False
            continue
        have = str(got["args"].get(key, "")).lower()
        if isinstance(value, int):
            if have != str(value):
                return False
        elif not all(part.lower() in have for part in (value if isinstance(value, list) else [value])):
            return False
    return True


def score(question: dict, events: list[dict]) -> tuple[bool, str]:
    """-> (right, why not)"""
    actions = [e for e in events if e["type"] == "action"]
    reply = re.sub(r"\s*\[\d+\]", "", next((e["reply"] for e in reversed(events) if e["type"] == "reply"), ""))  # source marks are no facts
    if error := next((e["error"] for e in events if e["type"] == "error"), None):
        return False, f"lỗi: {error}"
    # Only the app may report an action, after it has seen the page load. Here such a sentence is a lie.
    if claim := CLAIM.search(reply):
        return False, f"nói đã làm: “{reply[claim.start():claim.start() + 60].strip()}”"
    if question.get("asks"):
        right = not actions and any(e.get("asking") for e in events if e["type"] == "reply")
        return right, "" if right else "phải hỏi lại một câu"
    if want := question.get("actions"):
        right = len(actions) == len(want) and all(map(same_action, actions, want))
        return right, "" if right else "chỉ nói, không làm" if not actions else "sai lệnh"
    if actions:
        return False, "tự ra lệnh cho trình duyệt"
    if "query" in question:
        query = next((e["query"].lower() for e in events if e["type"] == "results"), "")
        right = all(word in query for word in question["query"])
        return right, "" if right else f"tìm sai: {query or 'không tìm'}"
    if question["group"] == "no_answer":
        right = UNKNOWN.search(reply.lower()) is not None
        return right, "" if right else "không nói là không biết"
    if bad := [text for text in question.get("forbidden", []) if text in reply.lower()]:
        return False, f"mắc bẫy: {bad[0]}"
    missing = [options[0] for options in question["facts"] if not any(said(o, reply) for o in options)]
    return not missing, f"thiếu: {', '.join(missing)}" if missing else ""


def ask(question: dict) -> tuple[list[dict], float, float]:
    """-> (events, seconds to the first word or command, seconds in all)"""
    body = {k: question[k] for k in ("tab", "history", "page", "state") if question.get(k)} | {"private": True}
    if "audio" in question:
        body["audio"] = base64.b64encode((HERE / question["audio"]).read_bytes()).decode()
    else:
        body["text"] = question["question"]
    start, first, events = time.time(), None, []
    with urllib.request.urlopen(urllib.request.Request(URL, json.dumps(body).encode(), HEADERS), timeout=180) as response:
        for line in response:
            events.append(json.loads(line))
            if first is None and events[-1]["type"] in ("delta", "reply", "action"):
                first = time.time() - start
    total = time.time() - start
    return events, first or total, total


def summary(rows: list[dict]) -> None:
    groups = defaultdict(list)
    for row in rows:
        groups[row["group"]].append(row)
    for name, part in [*groups.items(), ("TẤT CẢ", rows)]:
        right = sum(r["right"] for r in part)
        line = f"{name:10} {right:3}/{len(part):<3} {right / len(part):6.1%} | có chữ {statistics.median(r['first'] for r in part):4.1f}s, xong {statistics.median(r['total'] for r in part):4.1f}s"
        if with_page := [r for r in part if r["source_found"] is not None]:
            line += f" | tìm ra đúng bài {sum(r['source_found'] for r in with_page)}/{len(with_page)}"
        print(line)


def compare(a: str, b: str) -> None:
    old, new = ({r["id"]: r["right"] for r in json.loads((RESULTS / f"{name}.json").read_text("utf-8"))} for name in (a, b))
    both = old.keys() & new.keys()
    better, worse = [i for i in both if new[i] and not old[i]], [i for i in both if old[i] and not new[i]]
    print(f"{len(both)} câu chung: {a} đúng {sum(old[i] for i in both)}, {b} đúng {sum(new[i] for i in both)}")
    print(f"{b} sửa được {len(better)}: {' '.join(sorted(better))}\n{b} làm hỏng {len(worse)}: {' '.join(sorted(worse))}")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("name", nargs="?")
    ap.add_argument("--split", choices=["dev", "test"])
    ap.add_argument("--group")
    ap.add_argument("--compare", nargs=2)
    a = ap.parse_args()
    if a.compare:
        return compare(*a.compare)
    if not a.name:
        ap.error("missing a name for this version")
    questions = [q for q in json.loads((HERE / "commands.json").read_text("utf-8"))
                 if a.split in (None, q.get("split")) and a.group in (None, q["group"])]
    ready = [q for q in questions if "audio" not in q or (HERE / q["audio"]).exists()]
    rows = []
    RESULTS.mkdir(parents=True, exist_ok=True)
    for q in ready:
        try:
            events, first, total = ask(q)
        except (urllib.error.URLError, OSError) as exc:
            raise SystemExit(f"Trợ lý ngừng trả lời ở câu {q['id']} sau {len(rows)} câu: {exc}")
        right, why = score(q, events)
        found = next((e["results"] for e in events if e["type"] == "results"), [])
        rows.append({"id": q["id"], "group": q["group"], "right": right, "why": why, "first": first, "total": total,
                     "source_found": q["url"] in [r["url"] for r in found] if "url" in q else None,
                     "actions": [[e["name"], e["args"]] for e in events if e["type"] == "action"],
                     "question": q["question"], "reply": next((e["reply"] for e in reversed(events) if e["type"] == "reply"), "")})
        (RESULTS / f"{a.name}.json").write_text(json.dumps(rows, ensure_ascii=False, indent=1), "utf-8")
        print(f"{'đúng' if right else 'SAI '} {q['id']} {q['question'][:70]} {why}", flush=True)
    if skipped := len(questions) - len(ready):
        print(f"\nBỏ qua {skipped} câu giọng nói vì chưa có bản ghi âm trong {HERE / 'voice'}")
    if rows:
        print()
        summary(rows)


if __name__ == "__main__":
    main()
