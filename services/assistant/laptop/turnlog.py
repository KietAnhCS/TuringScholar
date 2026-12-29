"""One line per question: what was asked, searched, chosen and dropped, and how long each step took.

    python laptop/turnlog.py [20]     # the latest turns

Kept outside the project folder, because that folder is synced to OneDrive. Files older than a week are deleted.
Nothing is written for private tabs or when saving history is off, and never the recording or the text of the open page.
"""
from __future__ import annotations

import datetime
import json
import os
import shutil
import sys
import time
from pathlib import Path

FOLDER = Path(os.environ.get("LOCALAPPDATA") or Path.home() / ".local" / "share") / "VnSearch" / "trace"
KEEP_DAYS = 7
NO_LOG = os.environ.get("ASSISTANT_NO_LOG") == "1"  # on a server the questions belong to other people


def machine() -> dict:
    """What is left on the whole machine, in GB."""
    state = {"disk_free": shutil.disk_usage(Path.home()).free}
    try:
        import psutil

        state |= {"ram_free": psutil.virtual_memory().available, "page_file": psutil.swap_memory().used}
        if torch := sys.modules.get("torch"):
            free, total = torch.cuda.mem_get_info()
            state["vram_used"] = total - free
    except Exception:  # no psutil or no GPU: the other numbers are still useful
        pass
    return {name: round(value / 2**30, 2) for name, value in state.items()}


class Turn:
    """Follows the events of one answer. `save` never raises: a full disk must not cost the user the answer."""

    def __init__(self, data: dict, folder: Path = FOLDER):
        # Dictation for the plain search box, or reading a report aloud, is not a question to the assistant.
        self.private = NO_LOG or bool(data.get("private")) or data.get("mode") in ("transcribe", "speak")
        self.folder, self.start = folder, time.perf_counter()
        self.row = {"at": datetime.datetime.now().isoformat(timespec="seconds"), "input": "voice" if data.get("audio") else "text",
                    "page_chars": len(str((data.get("page") or {}).get("text", ""))), "steps": []}

    def seen(self, event: dict) -> None:
        now, kind = round(time.perf_counter() - self.start, 2), event["type"]
        if kind == "stage":
            self.row["steps"].append([event["stage"], now])
        elif kind == "trace":
            self.row.setdefault("detail", []).append({k: v for k, v in event.items() if k != "type"})
        elif kind == "transcript":
            self.row["question"] = event["transcript"]
        elif kind == "results":
            self.row |= {"query": event["query"], "results": [r["url"] for r in event["results"]]}
        elif kind == "cite":
            self.row.setdefault("cited", []).extend([c["url"], c["quote"][:80]] for c in event["citations"])
        elif kind == "action":
            self.row.setdefault("actions", []).append([event["name"], event["args"]])
        elif kind == "reply":
            self.row["reply"] = event["reply"]
        elif kind == "audio":
            self.row.setdefault("first_audio", now)
        if kind in ("delta", "reply", "action"):
            self.row.setdefault("first_answer", now)

    def save(self, error: BaseException | None = None) -> None:
        if self.private:
            return
        try:
            self.row |= {"seconds": round(time.perf_counter() - self.start, 2), "machine": machine()}
            if error is not None:
                self.row["error"] = "người dùng bấm dừng" if isinstance(error, GeneratorExit) else repr(error)[:300]
            self.folder.mkdir(parents=True, exist_ok=True)
            path = self.folder / f"{datetime.date.today()}.jsonl"
            if not path.exists():
                forget_old(self.folder)
            with path.open("a", encoding="utf-8") as file:
                file.write(json.dumps(self.row, ensure_ascii=False) + "\n")
        except Exception as exc:
            print(f"trace error: {exc!r}")


def forget_old(folder: Path) -> None:
    oldest = datetime.date.today() - datetime.timedelta(days=KEEP_DAYS)
    for path in folder.glob("????-??-??.jsonl"):
        if path.stem < str(oldest):
            path.unlink()


def main() -> None:
    rows = [json.loads(line) for path in sorted(FOLDER.glob("*.jsonl")) for line in path.read_text("utf-8").splitlines()]
    for row in rows[-int(sys.argv[1]) if len(sys.argv) > 1 else -20:]:
        print(f"\n{row['at']}  {row.get('question', '?')}\n  {row.get('first_answer', '-')}s có chữ, {row['seconds']}s xong | "
              + " → ".join(f"{name} {at}s" for name, at in row["steps"]) + f" | {row['machine']}")
        if "query" in row:
            print(f"  tìm: {row['query']} → {len(row['results'])} bài")
        for name, args in row.get("actions", []):
            print(f"  lệnh: {name} {args}")
        print(f"  {'LỖI ' + row['error'] if 'error' in row else row.get('reply', '')[:200]}")
    if not rows:
        print(f"Chưa có lượt nào trong {FOLDER}")


if __name__ == "__main__":
    main()
