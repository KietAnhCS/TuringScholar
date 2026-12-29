"""python -m ml.scholar [collect | crawl | build | deadlines | venue <name>]"""
from __future__ import annotations

import argparse
import sys
from datetime import date

from ml.scholar import build, conferences, corpus, crawl, ranking
from ml.scholar.store import Store


def lookup(name: str) -> None:
    table = ranking.load(log=lambda _: None)
    words = ranking.key(name).split()
    found = [v for v in table.venues() if name.lower() == v.get("acronym", "").lower()]
    found += [v for v in table.venues() if v not in found and words and all(w in ranking.key(v["name"]).split() for w in words)]
    if not found:
        print("Không có trong bảng xếp hạng.")
    for venue in found[:20]:
        score = f" · {venue['scoreName']} {venue['score']}" if "score" in venue else ""
        print(f"{venue['rank']:3} {venue.get('acronym', ''):10} {venue['name']} ({venue['rankBy']}{score})")


def deadlines(count: int = 25) -> None:
    today = date.today()
    coming = sorted((e for e in conferences.load() if e["deadline"] >= today.isoformat()), key=lambda e: e["deadline"])
    for entry in coming[:count]:
        left = (date.fromisoformat(entry["deadline"]) - today).days
        print(f"còn {left:3} ngày  {entry['deadline']}  {entry['rank'] or '-':2}  {entry['acronym'] or entry['name'][:60]}"
              f"  ({entry['place']})")


def main() -> int:
    parser = argparse.ArgumentParser(prog="python -m ml.scholar", description="Thu thập bài báo và hội nghị.")
    parser.add_argument("command", nargs="?", default="collect",
                        choices=["collect", "crawl", "build", "rank", "deadlines", "venue"],
                        help="collect: thu thập rồi dựng kho (mặc định); crawl: chỉ thu thập; build (hoặc rank): dựng "
                             "kho và xếp hạng từ dữ liệu đã có; deadlines: hạn nộp sắp tới; venue <tên>: tra hạng")
    parser.add_argument("name", nargs="*")
    parser.add_argument("--only", help=f"chỉ các nguồn này, cách nhau bằng dấu phẩy: {','.join(crawl.SOURCES)}")
    parser.add_argument("--wait", action="store_true", help="hết hạn mức OpenAlex thì chờ rồi đi tiếp")
    parser.add_argument("--limit", type=int, default=build.DEFAULT_LIMIT, help="số tài liệu tối đa của kho")
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding="utf-8", line_buffering=True)

    if args.command == "venue":
        lookup(" ".join(args.name))
        return 0
    if args.command == "deadlines":
        deadlines()
        return 0
    failed: list[str] = []
    if args.command in ("collect", "crawl"):
        names = [n.strip() for n in args.only.split(",")] if args.only else crawl.SOURCES
        failed = crawl.run(names, wait=args.wait)
        if failed:
            print(f"Nguồn lỗi: {', '.join(failed)}")
    if args.command != "crawl":
        counts = build.build(Store(), args.limit)
        print("Kho: " + ", ".join(f"{name} {number}" for name, number in counts.items()))
        print(f"Ghi vào {corpus.CORPUS}")
    return 1 if failed and args.command == "crawl" else 0


if __name__ == "__main__":
    raise SystemExit(main())
