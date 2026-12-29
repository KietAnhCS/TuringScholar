"""Papers of the listed conferences, the flagships and reputable journals, from DBLP's published dump
(https://dblp.org/xml/, one file of everything, meant for bulk use; its search pages are closed to programs).
DBLP has no abstracts and no citation counts."""
from __future__ import annotations

import gzip
import html
import re
from pathlib import Path

from ml.scholar import conferences
from ml.scholar.corpus import document
from ml.scholar.sources import download

URL = "https://dblp.org/xml/dblp.xml.gz"
CLOSE = re.compile(r"</(article|inproceedings|proceedings|book|incollection|phdthesis|mastersthesis|www|data)>")
KEY = re.compile(r'<(article|inproceedings) [^>]*?key="([^"]+)"')
FIELD = {name: re.compile(rf"<{name}(?: [^>]*)?>(.*?)</{name}>", re.S)
         for name in ("title", "year", "booktitle", "journal", "author", "ee")}
PART = re.compile(r"\s*(?:\([^)]*\)|\d+)$")  # "MICCAI (1)", "NAACL (Long Papers)"


def one(name: str, record: str) -> str:
    found = FIELD[name].search(record)
    return html.unescape(re.sub(r"<[^>]+>", "", found[1])).strip() if found else ""


def parse(record: str, venues: dict[str, dict], min_year: int) -> dict | None:
    """A record of the corpus, or None for anything not asked for."""
    head = KEY.search(record)
    if not head or head[2].startswith("dblpnote/"):
        return None
    year = one("year", record)
    if not year.isdigit() or int(year) < min_year:
        return None
    if head[1] == "inproceedings":
        booktitle = one("booktitle", record)
        venue = venues.get(booktitle.lower()) or venues.get(PART.sub("", booktitle).lower())
        if not venue:
            return None
        name, kind, listed, core = venue["venue"], "conference", venue["rank"], venue["core"]
    else:
        journal = conferences.JOURNALS.get(one("journal", record))
        if not journal:
            return None
        name, kind, listed, core = journal, "journal", "", True
    title = one("title", record).rstrip(".")
    links = [html.unescape(e) for e in FIELD["ee"].findall(record)]
    if not title or not links:
        return None
    url = next((u for u in links if "doi.org/" in u), links[0])
    pdf = next((u for u in links if u.endswith(".pdf") or "arxiv.org/pdf" in u), "")
    authors = [re.sub(r"\s+\d{4}$", "", html.unescape(a)) for a in FIELD["author"].findall(record)]
    doc = document(url, title, title, kind="paper", published=f"{year}-01-01T00:00:00Z", authors=authors,
                   venue=name, pdf=pdf)
    doc["info"].update(venueType=kind, coreLookup=core, **({"listRank": listed} if listed else {}))
    return doc


def records(path: Path):
    """The <article> and <inproceedings> elements of the dump, one string each."""
    with gzip.open(path, "rt", encoding="latin-1") as file:
        pending = ""
        while chunk := file.read(1 << 22):
            pending += chunk
            start = 0
            for close in CLOSE.finditer(pending):
                yield pending[start:close.end()]
                start = close.end()
            pending = pending[start:]


def crawl(store, folder: Path, log=print, min_year: int = 2021) -> None:
    venues = conferences.booktitles(conferences.load())
    path = download(URL, folder / "dblp.xml.gz", log)
    store.clear("dblp")
    batch, found, seen = [], 0, 0
    for record in records(path):
        seen += 1
        if seen % 1_000_000 == 0:
            log(f"đã đọc {seen // 1_000_000} triệu bản ghi, lấy {found + len(batch)} bài")
        if "<booktitle>" not in record and "<journal>" not in record:
            continue
        if doc := parse(record, venues, min_year):
            batch.append(doc)
        if len(batch) >= 2000:
            store.add("dblp", batch)
            found, batch = found + len(batch), []
    store.add("dblp", batch)
    log(f"xong: {found + len(batch)} bài")
