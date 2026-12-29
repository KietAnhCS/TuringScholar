"""The corpus file the Rust engine reads: one JSON array of documents (`WebDocument`), written by the crawler."""
from __future__ import annotations

import html
import json
import os
import re
from datetime import datetime, timezone
from pathlib import Path

DATA = Path(__file__).resolve().parents[2] / "services" / "search" / "data" / "scholar"
CORPUS = DATA / "documents.json"


def now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def plain(text: str | None) -> str:
    """Text without markup: titles from publishers carry <i>, <sub> and MathML."""
    text = re.sub(r"<[^>]{0,300}>", " ", html.unescape(text or ""))
    return " ".join(text.split())


def shorten(text: str, limit: int) -> str:
    if len(text) <= limit:
        return text
    return text[:limit].rsplit(" ", 1)[0] + "…"


def document(url: str, title: str, text: str, *, kind: str, language: str = "en", published: str = "",
             authors: list[str] | None = None, venue: str = "", citations: int | None = None, pdf: str = "",
             summary: str = "") -> dict:
    """One corpus entry. Authors and venue are also put into the body, so that they can be searched."""
    authors = [a for a in (plain(a) for a in authors or []) if a]
    venue = plain(venue)
    text = text.strip()
    by_line = " · ".join(part for part in (", ".join(authors[:12]), venue) if part)
    info: dict = {"kind": kind, "authors": authors[:20]}
    if venue:
        info["venue"] = venue
    if citations is not None:
        info["citations"] = citations
    if pdf.startswith("https://") or pdf.startswith("http://"):
        info["pdfUrl"] = pdf
    doc = {"url": url, "title": plain(title), "metaDescription": shorten(plain(summary or text), 320),
           "bodyText": f"{text}\n{by_line}" if by_line else text, "outlinks": [], "crawledAt": now(),
           "language": language, "info": info}
    if published:
        doc["publishedAt"] = published
    return doc


def title_key(title: str) -> str:
    return re.sub(r"\W+", "", title.lower())


def key_of(doc: dict) -> str:
    """What makes two records the same work: the title of a paper (journal, conference and preprint copies have
    different addresses), the address of anything else."""
    if doc.get("info", {}).get("kind") == "paper":
        title = title_key(doc["title"])
        if len(title) > 8:  # a shorter one is too common to tell works apart
            return "paper:" + title
    return doc["url"]


def quality(doc: dict) -> tuple:
    info = doc.get("info", {})
    venue = info.get("venue")
    published = bool(venue) and venue != "arXiv" and info.get("venueType") != "repository"
    return published, len(doc.get("bodyText", "")) > 300, info.get("citations") or 0


def combine(one: dict, other: dict) -> dict:
    """The better copy, with what only the other one knows: a PDF, an abstract, the citation count."""
    best, rest = (other, one) if quality(other) > quality(one) else (one, other)
    info, extra = best.get("info", {}), rest.get("info", {})
    for name in ("pdfUrl", "issn", "sourceId", "publisher", "listRank", "computerScience"):
        if name not in info and extra.get(name):
            info[name] = extra[name]
    if (extra.get("citations") or 0) > (info.get("citations") or 0):
        info["citations"] = extra["citations"]
    if len(best.get("bodyText", "")) <= 300 < len(rest.get("bodyText", "")):
        best["bodyText"], best["metaDescription"] = rest["bodyText"], rest["metaDescription"]
    return best


def add_once(records: dict[str, dict], doc: dict) -> None:
    """Puts a record into `records` (key_of -> document), merging it with a copy already there."""
    if doc.get("url") and doc.get("title"):
        key = key_of(doc)
        records[key] = combine(records[key], doc) if key in records else doc


def merge(old: list[dict], new: list[dict]) -> list[dict]:
    """The new copy of a page replaces the old one; a paper listed twice is kept once."""
    by_url = {d["url"]: d for d in [*old, *new] if d.get("url") and d.get("title")}
    records: dict[str, dict] = {}
    for doc in by_url.values():
        add_once(records, doc)
    out = list(records.values())
    for number, doc in enumerate(out):
        doc["docId"] = number
    return out


def load(path: Path) -> list:
    return json.loads(path.read_text(encoding="utf-8")) if path.is_file() else []


def write(path: Path, value: list) -> None:
    """Replaces the file in one step, so a running engine never reads half of it."""
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(json.dumps(value, ensure_ascii=False, indent=1), encoding="utf-8")
    os.replace(temporary, path)
