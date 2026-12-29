"""arXiv in bulk, over OAI-PMH (https://info.arxiv.org/help/oa/), month by month from the newest. When the authors
say where the paper was accepted, that conference is noted, so that it can be ranked."""
from __future__ import annotations

import re
import time
import xml.etree.ElementTree as ET
from datetime import date, timedelta

import httpx

from ml.scholar.corpus import document, plain
from ml.scholar.sources import client

URL = "https://oaipmh.arxiv.org/oai"
OAI = "{http://www.openarchives.org/OAI/2.0/}"
ARX = "{http://arxiv.org/OAI/arXiv/}"
SETS = ["cs:cs", "eess:eess"]
PAUSE = 3.0  # arXiv asks for one request every three seconds
ACCEPTED = re.compile(r"(?:accepted (?:at|to|by|in|for publication (?:at|in))|to appear (?:in|at)|published (?:in|at)|"
                      r"presented at|camera[- ]ready (?:for|version of|version for)|in proceedings of)\s+"
                      r"(?:the\s+)?([^.;\n]{3,100})", re.I)


def accepted_at(comments: str, journal_ref: str) -> str:
    """Where the authors say it was published, or ""."""
    if journal_ref:
        return journal_ref
    found = ACCEPTED.search(comments)
    return found[1].strip() if found else ""


def parse(body: bytes) -> tuple[list[dict], str]:
    """-> (records, resumption token or "")."""
    if b"<!DOCTYPE" in body or b"<!ENTITY" in body:
        raise ValueError("not an OAI answer")
    root = ET.fromstring(body)
    error = root.find(OAI + "error")
    if error is not None:
        if error.get("code") == "noRecordsMatch":
            return [], ""
        raise ValueError(f"OAI {error.get('code')}: {error.text}")
    docs = []
    for meta in root.iter(ARX + "arXiv"):
        def text(name: str) -> str:
            return plain(meta.findtext(ARX + name, ""))

        number, title, abstract = text("id"), text("title"), text("abstract")
        if not number or not title or len(abstract) < 100:
            continue
        authors = [" ".join(plain(a.findtext(ARX + part, "")) for part in ("forenames", "keyname")).strip()
                   for a in meta.iter(ARX + "author")]
        created = text("created")
        doc = document(f"https://arxiv.org/abs/{number}", title, abstract, kind="paper", authors=authors[:30],
                       published=f"{created}T00:00:00Z" if created else "", venue="arXiv",
                       pdf=f"https://arxiv.org/pdf/{number}")
        if claimed := accepted_at(text("comments"), text("journal-ref")):
            doc["info"]["acceptedAt"] = claimed
        docs.append(doc)
    token = root.find(f"{OAI}ListRecords/{OAI}resumptionToken")
    return docs, (token.text or "").strip() if token is not None else ""


def months(count: int, today: date | None = None):
    """(first day, last day) of each month, the current one first."""
    day = today or date.today()
    for _ in range(count):
        first = day.replace(day=1)
        yield first, day
        day = first - timedelta(days=1)


def crawl(store, log=print, months_back: int = 12, limit: int = 200_000, pause: float = PAUSE) -> None:
    taken = 0
    with client() as http:
        for first, last in months(months_back):
            for group in SETS:
                if taken >= limit:
                    return
                key = f"arxiv:{group}:{first:%Y-%m}"
                state = store.get(key)
                current = first.month == date.today().month and first.year == date.today().year
                if state.get("done") and not current:
                    continue
                token = "" if state.get("done") else state.get("token", "")
                count = 0 if state.get("done") else state.get("records", 0)
                while True:
                    params = ({"verb": "ListRecords", "resumptionToken": token} if token else
                              {"verb": "ListRecords", "metadataPrefix": "arXiv", "set": group,
                               "from": first.isoformat(), "until": last.isoformat()})
                    docs, token = fetch(http, params, log, pause)
                    if docs is None:
                        return
                    store.add("arxiv", docs)
                    count, taken = count + len(docs), taken + len(docs)
                    store.put(key, {"token": token, "records": count, "done": not token})
                    log(f"{group} {first:%Y-%m}: {count} bài (tổng lượt này {taken})")
                    if not token or taken >= limit:
                        break
                    time.sleep(pause)


def fetch(http: httpx.Client, params: dict, log, pause: float) -> tuple[list[dict] | None, str]:
    for attempt in range(6):
        try:
            response = http.get(URL, params=params)
            if response.status_code == 503:  # "come back later"
                time.sleep(float(response.headers.get("retry-after") or 30))
                continue
            response.raise_for_status()
            return parse(response.content)
        except (httpx.HTTPError, ValueError, ET.ParseError) as error:
            log(f"lỗi (lần {attempt + 1}): {error}")
            time.sleep(pause * 3 * (attempt + 1))
    log("bỏ cuộc, lần chạy sau đi tiếp từ đây.")
    return None, ""
