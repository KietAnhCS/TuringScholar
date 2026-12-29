"""Journals and conferences with abstracts, citation counts and free PDFs, from the OpenAlex API. A plan of
filtered queries, one page of each in turn, so that whatever budget there is spreads over every subject.

Without a key the budget is shared by everyone on the network's address; OPENALEX_API_KEY gives one's own."""
from __future__ import annotations

import os
import time
from datetime import date, timedelta

import httpx

from ml.scholar.corpus import document
from ml.scholar.sources import client

URL = "https://api.openalex.org/works"
FIELDS = ("id,doi,title,publication_date,authorships,primary_location,best_oa_location,locations,cited_by_count,"
          "abstract_inverted_index,language,primary_topic")
BASE = "has_abstract:true,language:en,is_retracted:false,type:article|review"
CS_SUBFIELDS = range(1702, 1713)
BUILDING = "2215|2205|2216"  # building and construction, civil and structural engineering, architecture
OTHER_FIELDS = ["22", "27|36|28", "23|19|11", "31|25|16|15", "14|20|33|18", "21", "26|13|24"]
RESERVE_USD = 0.012  # kept for ranking the journals afterwards


def plan(today: date | None = None) -> list[dict]:
    """The queries. `pages` bounds each one."""
    today = today or date.today()
    since = f"from_publication_date:{today.year - 5}-01-01"
    fresh = f"from_publication_date:{(today - timedelta(days=365)).isoformat()},to_publication_date:{today.isoformat()}"
    cited, newest = "cited_by_count:desc", "publication_date:desc"
    journal, conference = "primary_location.source.type:journal", "primary_location.source.type:conference"
    tasks = []

    def add(name: str, filters: str, sort: str, pages: int) -> None:
        tasks.append({"name": name, "filter": f"{BASE},{filters}", "sort": sort, "pages": pages})

    # Construction with AI first: it is the smallest field and the hardest to get.
    building = f"primary_topic.subfield.id:{BUILDING},topics.field.id:17"
    add("xd-cited", f"{building},{since}", cited, 40)
    add("xd-new", f"{building},{fresh}", newest, 15)
    add("xd-ai", f"primary_topic.subfield.id:{BUILDING},topics.subfield.id:1702|1707,{since}", cited, 20)
    for field in OTHER_FIELDS:
        other = f"topics.subfield.id:1702|1707,primary_topic.field.id:{field}"
        add(f"ln-{field}-cited", f"{other},{since}", cited, 25)
        add(f"ln-{field}-new", f"{other},{fresh},{journal}", newest, 8)
    for subfield in CS_SUBFIELDS:
        one = f"primary_topic.subfield.id:{subfield}"
        add(f"cs{subfield}-journal", f"{one},{since},{journal}", cited, 25)
        add(f"cs{subfield}-conf", f"{one},{since},{conference}", cited, 15)
        add(f"cs{subfield}-new", f"{one},{fresh},{journal}", newest, 10)
        add(f"cs{subfield}-classic", one, cited, 5)
    return tasks


def abstract_of(inverted: dict | None) -> str:
    """OpenAlex gives word -> positions."""
    words = sorted((position, word) for word, positions in (inverted or {}).items() for position in positions)
    return " ".join(word for _, word in words)


def day(text: str) -> str:
    """A publication day as a timestamp; a cover date in the future means "now"."""
    return f"{min(text[:10], date.today().isoformat())}T00:00:00Z" if text else ""


def pdf_of(work: dict) -> str:
    """The first copy that can be downloaded free of charge. OpenAlex takes these from Unpaywall."""
    places = [work.get("best_oa_location"), work.get("primary_location"), *(work.get("locations") or [])]
    return next((p["pdf_url"] for p in places if p and p.get("pdf_url")), "")


def from_work(work: dict) -> dict | None:
    location = work.get("primary_location") or {}
    source = location.get("source") or {}
    abstract = abstract_of(work.get("abstract_inverted_index"))
    url = work.get("doi") or location.get("landing_page_url") or ""
    if not url.startswith("http") or not work.get("title") or len(abstract) < 200:
        return None
    doc = document(
        url, work["title"], abstract, kind="paper", language=work.get("language") or "en",
        published=day(work.get("publication_date") or ""),
        authors=[(a.get("author") or {}).get("display_name") or "" for a in work.get("authorships") or []],
        venue=source.get("display_name") or location.get("raw_source_name") or "",
        citations=work.get("cited_by_count") or 0, pdf=pdf_of(work))
    topic = (work.get("primary_topic") or {}).get("field") or {}
    details = {"venueType": source.get("type"), "issn": source.get("issn"),
               "sourceId": (source.get("id") or "").rsplit("/", 1)[-1],
               "publisher": source.get("host_organization_name"),
               "computerScience": str(topic.get("id", "")).endswith("/17")}
    doc["info"].update({key: value for key, value in details.items() if value})
    return doc


def crawl(store, log=print, wait: bool = False, http: httpx.Client | None = None, pause: float = 0.15) -> None:
    key = os.environ.get("OPENALEX_API_KEY", "")
    http = http or client()
    headers = {"Authorization": f"Bearer {key}"} if key else {}
    requests = taken = 0
    while True:
        active = False
        for task in plan():
            state = store.get(f"openalex:{task['name']}")
            if state.get("done") or state.get("pages", 0) >= task["pages"]:
                continue
            params = {"filter": task["filter"], "sort": task["sort"], "per_page": 200, "select": FIELDS,
                      "cursor": state.get("cursor") or "*"}
            try:
                response = http.get(URL, params=params, headers=headers)
                if response.status_code == 429:
                    seconds = float(response.json().get("retryAfter") or 3600)
                    if not wait or seconds > 12 * 3600:
                        log(f"hết hạn mức hôm nay (mở lại sau {seconds / 3600:.1f} giờ); lần chạy sau đi tiếp.")
                        return
                    log(f"hết hạn mức, chờ {seconds / 60:.0f} phút rồi đi tiếp…")
                    time.sleep(seconds + 30)
                    active = True
                    continue
                response.raise_for_status()
                answer = response.json()
                docs = [d for d in map(from_work, answer["results"]) if d]
            except (httpx.HTTPError, ValueError, KeyError) as error:
                log(f"{task['name']}: {error}")
                time.sleep(5)
                continue
            store.add("openalex", docs)
            cursor = (answer.get("meta") or {}).get("next_cursor")
            store.put(f"openalex:{task['name']}",
                      {"cursor": cursor, "pages": state.get("pages", 0) + 1, "done": not cursor})
            active = True
            requests, taken = requests + 1, taken + len(docs)
            if requests % 20 == 0:
                log(f"{requests} lượt, {taken} bài")
            left = float(response.headers.get("x-ratelimit-remaining-usd") or 1)
            if left < RESERVE_USD:
                log(f"giữ phần hạn mức còn lại để xếp hạng; đã lấy {taken} bài.")
                return
            time.sleep(pause)
        if not active:
            log(f"xong kế hoạch: {requests} lượt, {taken} bài.")
            return
