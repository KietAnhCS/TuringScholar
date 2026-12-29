"""Computational linguistics (ACL, EMNLP, NAACL, COLING, PACLIC...) from the ACL Anthology's published dump
(https://aclanthology.org/anthology+abstracts.bib.gz): abstracts and a free PDF for every paper."""
from __future__ import annotations

import gzip
import re
from pathlib import Path

from ml.scholar.corpus import document
from ml.scholar.sources import download

URL = "https://aclanthology.org/anthology+abstracts.bib.gz"
FIELD = re.compile(r'^\s{4}(\w+) = (?:"((?:[^"\\]|\\.|\n)*?)"|\{((?:.|\n)*?)\}|(\w+)),?\s*$', re.M)
ACCENT = re.compile(r"\\[`'^\"~=.uvHc]\s*\{?\\?([A-Za-z])\}?")
# "2024.acl-long.1": the main tracks of the ranked conferences. Findings and workshops carry no rank.
MAIN = re.compile(r"/(\d{4})\.(acl|emnlp|naacl|coling|eacl|aacl)-(?:long|short|main)\b")
OLD_ID = re.compile(r"/([A-Z])\d\d-")


def clean(value: str) -> str:
    value = ACCENT.sub(r"\1", value)
    value = re.sub(r"\\([&%_#$])", r"\1", value)
    return " ".join(re.sub(r"[{}]", "", value).split())


def parse(entry: str, min_year: int) -> dict | None:
    fields = {m[1].lower(): m[2] or m[3] or m[4] or "" for m in FIELD.finditer(entry)}
    title, url, year = clean(fields.get("title", "")), fields.get("url", "").strip(), fields.get("year", "")
    venue = clean(fields.get("booktitle") or fields.get("journal") or "")
    if not title or not url.startswith("http") or not venue or not year.isdigit() or int(year) < min_year:
        return None
    main = MAIN.search(url)
    if main:
        venue = main[2].upper()
    abstract = clean(fields.get("abstract", ""))
    authors = [" ".join(reversed([p.strip() for p in clean(a).split(",", 1)]))
               for a in re.split(r"\s+and\s+", fields.get("author", "")) if a.strip()]
    doc = document(url, title, abstract or title, kind="paper", published=f"{year}-01-01T00:00:00Z",
                   authors=authors, venue=venue, pdf=url.rstrip("/") + ".pdf")
    journal = "journal" in fields
    doc["info"].update(venueType="journal" if journal else "conference", coreLookup=bool(main),
                       publisher="ACL Anthology")
    return doc


def crawl(store, folder: Path, log=print, min_year: int = 2019) -> None:
    path = download(URL, folder / "anthology+abstracts.bib.gz", log)
    with gzip.open(path, "rt", encoding="utf-8", errors="replace") as file:
        entries = re.split(r"(?m)^@", file.read())
    docs = [d for d in (parse(e, min_year) for e in entries) if d]
    store.clear("acl")
    store.add("acl", docs)
    log(f"xong: {len(docs)} bài")
