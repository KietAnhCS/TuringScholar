"""Dữ liệu dạy mô hình chọn công cụ cho trình duyệt.

    python colab/du_lieu.py kiem     kiểm tra các tệp trong can_duyet và da_duyet
    python colab/du_lieu.py chia     da_duyet -> train, dev, test (chỉ lấy dòng có cột approved là x)
    python colab/du_lieu.py nhap     bản nháp từ can_duyet để xem cấu trúc; train_lora.py không chịu học từ bản này

Dữ liệu nằm ở Datafinetuning/browser, cấu trúc thư mục theo gói ZAC 2026 LifeMate, nội dung tự viết.

Lời nhắc và danh sách công cụ lấy thẳng từ laptop/search_server.py, nên lúc học giống hệt lúc chạy.
"""
from __future__ import annotations

import csv
import datetime
import difflib
import hashlib
import json
import random
import re
import shutil
import sys
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
DATA = HERE.parents[2] / "Datafinetuning" / "browser"
EVAL = HERE.parent / "laptop" / "eval"
sys.path[:0] = [str(HERE.parent / "laptop"), str(HERE.parent)]

COLUMNS = ["id", "group", "open_page_title", "open_page_url", "previous_turns", "spoken_text", "heard_gipformer", "heard_whisper", "correct_command", "approved", "note"]
YES, NO = {"x", "ok", "yes", "1"}, {"", "no", "bo", "0"}
SPLITS = {"train": 0.65, "dev": 0.15, "test": 0.20}
SEED = 2026


def read(folder: str) -> list[dict]:
    rows = []
    for path in sorted((DATA / folder).glob("*.csv")):
        text = path.read_text("utf-8-sig")
        first = text.partition("\n")[0]
        for row in csv.DictReader(text.splitlines(), delimiter=max(",;\t", key=first.count)):  # Excel may save with ";"
            if lacking := set(COLUMNS) - set(row):
                raise SystemExit(f"{path.name}: thiếu cột {', '.join(sorted(lacking))}")
            rows.append({k: (row[k] or "").strip() for k in COLUMNS})
    return rows


def calls(text: str) -> list[dict]:
    """"search_on_site | site=youtube | query=nhạc >> read_page | question=…" -> [{"name", "arguments"}]"""
    found = []
    for part in text.split(">>"):
        name, *args = [p.strip() for p in part.split("|")]
        arguments = {k.strip(): v.strip() for k, _, v in (a.partition("=") for a in args)}
        found.append({"name": name, "arguments": {k: int(v) if k == "number" and v.isdigit() else v for k, v in arguments.items()}})
    return found


def talk(text: str) -> list[dict]:
    """"User: … || Assistant: …" -> messages"""
    roles = {"User": "user", "Assistant": "assistant"}
    messages = []
    for line in filter(None, (t.strip() for t in text.split("||"))):
        who, _, said = line.partition(":")
        if who not in roles:
            raise ValueError(f"lượt trước phải bắt đầu bằng 'User:' hoặc 'Assistant:', không phải '{who}'")
        messages.append({"role": roles[who], "content": said.strip()})
    return messages


def problems(row: dict, tools: list[dict]) -> list[str]:
    """Why a row cannot be used, as far as a program can see."""
    known = {t["function"]["name"]: t["function"]["parameters"]["properties"] for t in tools}
    found = []
    if not row["spoken_text"]:
        found.append("chưa có câu nói")
    if bool(row["heard_gipformer"]) != bool(row["heard_whisper"]):
        found.append("hai bản nghe phải có cả hai hoặc bỏ trống cả hai")
    for n, call in enumerate(calls(row["correct_command"])):
        name, args = call["name"], call["arguments"]
        if name not in known:
            found.append(f"không có công cụ '{name}'")
        elif set(args) != set(known[name]):
            found.append(f"{name} cần đúng các tham số: {', '.join(known[name]) or 'không có'}")
        else:
            for key, value in args.items():
                if value == "" or known[name][key].get("enum") and value not in known[name][key]["enum"]:
                    found.append(f"{name}: '{key}' không nhận giá trị '{value}'")
                if known[name][key]["type"] == "integer" and not isinstance(value, int):
                    found.append(f"{name}: '{key}' phải là số")
        if name in ("open_link", "read_page") and not row["open_page_title"] and n == 0:
            found.append(f"{name} cần có trang đang mở")
    try:
        talk(row["previous_turns"])
    except ValueError as exc:
        found.append(str(exc))
    return found


def scored() -> list[str]:
    """The questions that measure the assistant; training on them would make its score worthless."""
    return [q["question"] for q in json.loads((EVAL / "commands.json").read_text("utf-8"))]


def alike(a: str, b: str) -> float:
    a, b = a.lower().split(), b.lower().split()
    return difflib.SequenceMatcher(None, a, b, autojunk=False).ratio()


def plain(text: str) -> str:
    return " ".join(re.findall(r"\w+", text.lower()))


def check(rows: list[dict]) -> int:
    import commands as C
    from search_server import TOOLS

    exam, bad = scored(), 0
    for n, row in enumerate(rows):
        found = problems(row, TOOLS)
        if near := next((q for q in exam if alike(row["spoken_text"], q) >= 0.75), None):
            found.append(f"gần trùng câu chấm: {near}")
        if near := next((r["id"] for r in rows[:n] if r["id"] == row["id"] or alike(row["spoken_text"], r["spoken_text"]) >= 0.75), None):
            found.append(f"gần trùng mẫu {near}")
        if found:
            bad += 1
            print(f"{row['id']} {row['spoken_text'][:60]}\n    " + "\n    ".join(found))
        elif not row["heard_gipformer"] and C.understand(row["spoken_text"]):
            print(f"{row['id']} (chỉ báo) luật có sẵn đã hiểu câu này, mô hình ít khi gặp: {row['spoken_text'][:60]}")
    print(f"{len(rows)} mẫu, {bad} mẫu có vấn đề; " + ", ".join(f"{k} {v}" for k, v in Counter(r["group"] for r in rows).items()))
    return bad


def speech(row: dict, heard: dict | None) -> dict | None:
    """What the speech models make of the sentence. Mishearings written by hand in the CSV come first."""
    if row["heard_gipformer"]:
        a, b = row["heard_gipformer"], row["heard_whisper"]
        return {"source": "written", "gipformer": a, "whisper": b, "user_speech": f"<user_speech>\ngipformer: {a}\nwhisper: {b}\n</user_speech>"}
    return {"source": "models", **{k: heard[k] for k in ("gipformer", "whisper", "user_speech")}} if heard else None


def record(row: dict, reviewed: bool, heard: dict | None = None) -> dict:
    """One line of <split>.jsonl."""
    # The date is part of the prompt, so it differs between examples and cannot be learned by heart.
    now = datetime.datetime(2026, 7, 1, 8) + datetime.timedelta(hours=int(hashlib.sha256(row["id"].encode()).hexdigest(), 16) % (540 * 24))
    history, turns = [], 0
    for m in talk(row["previous_turns"]):
        if m["role"] == "user":
            turns += 1
            history.append({"role": "user", "audio": f"audio/{row['id']}/{row['id']}_u{turns}.wav" if heard else None, "audio_text": m["content"]})
        else:
            history.append({"role": "assistant", "text": m["content"]})
    page = {"title": row["open_page_title"], "url": row["open_page_url"]} if row["open_page_title"] else None
    asr = speech(row, heard)
    # The app gets typed and spoken requests, so a third of the samples is typed. Speech that was heard too badly
    # to follow would teach guessing, so it is typed as well.
    clear = asr and max(alike(plain(asr[k]), plain(row["spoken_text"])) for k in ("gipformer", "whisper")) >= 0.7
    spoken = clear and (asr["source"] == "written" or int(hashlib.md5(row["id"].encode()).hexdigest(), 16) % 3 != 0)
    return {"id": row["id"], "group": row["group"], "reviewed": reviewed,
            "audio": f"audio/{row['id']}/{row['id']}.wav" if heard else None, "audio_text": row["spoken_text"], "asr": asr, "input": "speech" if spoken else "text", "noise": heard["noise"] if heard else None,
            "context": {"current_time": now.isoformat(), "timezone": "Asia/Ho_Chi_Minh", "open_page": page},
            "history": history, "label": {"tool_calls": calls(row["correct_command"])}}


def catalog() -> dict:
    """The tools and the prompt of the running assistant."""
    from search_server import AT_HOME, ROUTER, TOOLS

    tools = [{**t["function"], "kind": "read" if t["function"]["name"] in ("web_search", "read_page", "answer_directly") else "write", "app": "browser"} for t in TOOLS]
    return {"schema_version": "1.0", "note": "kind: read = chỉ đọc hoặc trả lời, write = làm trình duyệt thay đổi",
            "system_prompt": ROUTER, "no_open_page": AT_HOME,
            "apps": [{"id": "browser", "name_vi": "Trình duyệt CocCoc-Plus", "group": "browser", "description": "Các lệnh trợ lý dùng để điều khiển trình duyệt và tìm tin", "tools": tools}]}


def write(rows: list[dict], reviewed: bool) -> None:
    path = DATA / "am_thanh" / "nghe.json"
    heard = json.loads(path.read_text("utf-8")) if path.exists() else {}
    heard = {r["id"]: heard[r["id"]] for r in rows if "user_speech" in heard.get(r["id"], {}) and heard[r["id"]]["said"][f"{r['id']}.wav"] == r["spoken_text"]}
    if len(heard) < len(rows):
        print(f"{len(rows) - len(heard)} mẫu chưa có âm thanh: chạy python colab/am_thanh.py nếu cần")
    tools = json.dumps(catalog(), ensure_ascii=False, indent=1)
    for name, part in split(rows).items():
        folder = DATA / name
        if folder.exists():  # only ever made by this program
            shutil.rmtree(folder)
        folder.mkdir()
        records = [record(r, reviewed, heard.get(r["id"])) for r in part]
        for r in records:
            if r["audio"]:
                shutil.copytree(DATA / "am_thanh" / r["id"], folder / "audio" / r["id"])
        (folder / f"{name}.jsonl").write_text("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in records), "utf-8", newline="\n")
        (folder / f"{name}_tools_catalog.json").write_text(tools, "utf-8", newline="\n")
        for r in records:
            state = folder / f"{name}_environment" / r["id"] / "state.json"
            state.parent.mkdir(parents=True)
            page = r["context"]["open_page"]
            state.write_text(json.dumps({"_meta": {"question_id": r["id"], "current_time": r["context"]["current_time"]},
                                         "browser": {"tabs": [page] if page else [], "active_tab": 0 if page else None}}, ensure_ascii=False, indent=1), "utf-8", newline="\n")
        if name == "test":  # what an answer file looks like; the calls are only examples
            (folder / "sample_submission.jsonl").write_text("".join(json.dumps({"id": r["id"], "tool_calls": c}, ensure_ascii=False) + "\n" for r, c in zip(
                records, (calls("browser_control | action=back"), calls("web_search | query=giá vàng"), calls("answer_directly")))), "utf-8", newline="\n")
        print(f"{name}: {len(part)} mẫu, {sum(r['input'] == 'speech' for r in records)} mẫu học bằng giọng nói")
    (DATA / "VERSION").write_text(f"version: 1.0\nbuilt: {datetime.date.today()}\nsamples: {len(rows)}\nreviewed: {'approved by the owner (cột approved trong da_duyet)' if reviewed else 'NO - draft, not for training'}\n", "utf-8", newline="\n")


def split(rows: list[dict]) -> dict[str, list[dict]]:
    """Every group, and every single browser command, is divided in the same proportions, so that none is missing
    from a part; the same rows always give the same parts."""
    groups, parts = defaultdict(list), {name: [] for name in SPLITS}
    for row in rows:
        single = row["group"] == "browser_control"
        groups[row["correct_command"] if single else row["group"]].append(row)
    for name in sorted(groups):
        part = sorted(groups[name], key=lambda r: r["id"])
        random.Random(f"{SEED}{name}").shuffle(part)
        dev, test = (max(1, round(SPLITS[k] * len(part))) if len(part) >= 3 else 0 for k in ("dev", "test"))
        for key, some in (("test", part[:test]), ("dev", part[test:test + dev]), ("train", part[test + dev:])):
            parts[key] += sorted(some, key=lambda r: r["id"])
    return parts


def main(what: str) -> None:
    if what == "kiem":
        raise SystemExit(1 if check(read("can_duyet") + read("da_duyet")) else 0)
    if what == "nhap":
        if read("da_duyet"):
            raise SystemExit("da_duyet đã có mẫu: dùng lệnh chia")
        rows = read("can_duyet")
        if check(rows):
            raise SystemExit("sửa các mẫu trên rồi chạy lại")
        return write(rows, False)
    rows = read("da_duyet")
    if strange := [r["id"] for r in rows if r["approved"].lower() not in YES | NO]:
        raise SystemExit(f"cột approved chỉ nhận x hoặc no, xem lại: {', '.join(strange)}")
    rows = [r for r in rows if r["approved"].lower() in YES]
    if not rows:
        raise SystemExit("da_duyet chưa có dòng nào ghi x ở cột approved")
    if check(rows):
        raise SystemExit("sửa các mẫu trên rồi chạy lại")
    write(rows, True)


if __name__ == "__main__":
    if sys.argv[1:] not in (["kiem"], ["chia"], ["nhap"]):
        raise SystemExit(__doc__)
    main(sys.argv[1])
