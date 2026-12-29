"""The web pages of the listed conferences (call for papers, topics, dates), read by the repository's polite
fetcher. Each conference is a document of the corpus, with or without a readable page."""
from __future__ import annotations

import asyncio

import lxml.html
from lxml import etree

from ml.crawler.fetcher import Fetcher
from ml.crawler.settings import Settings
from ml.scholar import conferences
from ml.scholar.corpus import document, plain, shorten


def page_text(markup: str) -> str:
    try:
        root = lxml.html.fromstring(markup)
    except (etree.LxmlError, ValueError):
        return ""
    etree.strip_elements(root, "script", "style", "noscript", "svg", "nav", "footer", with_tail=False)
    body = root.find("body")
    return plain((body if body is not None else root).text_content())


def record(entry: dict, page: str) -> dict:
    facts = [entry["name"], entry["acronym"],
             f"Hội nghị (conference) hạng {entry['rank']}" if entry["rank"] else "Hội nghị (conference)",
             f"Nơi tổ chức: {entry['place']}" if entry["place"] else "",
             f"Hạn nộp bài (submission deadline): {entry['deadlineText']}" if entry["deadlineText"] else "",
             f"Ngày hội nghị: {entry['dates']}" if entry["dates"] else ""]
    text = ". ".join(f for f in facts if f)
    doc = document(entry["link"], entry["name"], f"{text}. {shorten(page, 3000)}", kind="event",
                   venue=entry["acronym"] or entry["name"], summary=text,
                   published=f"{entry['deadline']}T00:00:00Z" if entry["deadline"] else "")
    doc["info"].update({k: v for k, v in (("rank", entry["rank"]), ("deadline", entry["deadline"]),
                                           ("eventDates", entry["dates"]), ("location", entry["place"])) if v})
    if entry["rank"]:
        doc["info"]["rankBy"] = conferences.LIST_NAME
    return doc


async def collect(entries: list[dict], log=print) -> list[dict]:
    async with Fetcher(Settings(browser=False)) as fetcher:
        async def one(entry: dict) -> dict:
            page = await fetcher.get(entry["link"])
            return record(entry, "" if page.error else page_text(page.html))

        return await asyncio.gather(*(one(e) for e in entries))


def crawl(store, log=print) -> None:
    entries = conferences.load()
    docs = asyncio.run(collect(entries, log))
    store.clear("events")
    store.add("events", docs)
    read = sum(1 for d in docs if len(d["bodyText"]) > 600)
    log(f"xong: {len(docs)} hội nghị, đọc được trang của {read}.")
