"""The raw store of the crawler: one JSON line per record and source, and where each source has got to.
Append-only, so a crawl that stops half way keeps everything and goes on from there."""
from __future__ import annotations

import json
import os
import threading
from pathlib import Path

from ml.scholar.corpus import DATA

RAW = DATA / "crawl"


class Store:
    def __init__(self, root: Path = RAW):
        self.root = root
        root.mkdir(parents=True, exist_ok=True)
        self.lock = threading.Lock()
        path = root / "state.json"
        self.state: dict = json.loads(path.read_text(encoding="utf-8")) if path.is_file() else {}

    def add(self, source: str, records: list[dict]) -> None:
        if not records:
            return
        lines = "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in records)
        with self.lock, (self.root / f"{source}.jsonl").open("a", encoding="utf-8") as file:
            file.write(lines)

    def clear(self, source: str) -> None:
        (self.root / f"{source}.jsonl").unlink(missing_ok=True)

    def read(self, source: str):
        path = self.root / f"{source}.jsonl"
        if not path.is_file():
            return
        with path.open(encoding="utf-8") as file:
            for line in file:
                try:
                    yield json.loads(line)
                except ValueError:  # the last line of a run that was killed
                    continue

    def get(self, key: str) -> dict:
        return dict(self.state.get(key, {}))

    def put(self, key: str, value: dict) -> None:
        with self.lock:
            self.state[key] = value
            temporary = self.root / "state.json.tmp"
            temporary.write_text(json.dumps(self.state, ensure_ascii=False), encoding="utf-8")
            os.replace(temporary, self.root / "state.json")
