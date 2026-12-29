"""From the raw store to the corpus the engine reads: keep what is in scope, keep each paper once, rank it, and
pick the best up to the size the machine can index."""
from __future__ import annotations

import json
import os
import re
from collections import Counter
from pathlib import Path

from ml.scholar import conferences, corpus, ranking, scope

DEFAULT_LIMIT = 100_000
RAW_SOURCES = ["openalex", "dblp", "acl", "arxiv", "events"]
SHARES = {scope.BUILDING: 0.25, scope.CROSS: 0.30}  # the rest is IT
PREPRINT_SHARE = 0.30
ABSTRACT_CHARS = 2500
NOT_A_PAPER = re.compile(r"^(?:preface|editorial|front ?matter|foreword|welcome|message from|table of contents|"
                         r"proceedings of|author index|keynote)\b", re.I)
TOKEN = re.compile(r"\b[A-Z][A-Za-z]*[A-Z][A-Za-z]*\b|\b[A-Z]{3,}\b")
NOT_VENUES = {"IEEE", "ACM", "LNCS", "LNAI", "USA", "CVF", "PMLR", "SPRINGER", "PROC", "PROCEEDINGS"}


def accepted_venue(claim: str, table: ranking.Ranks, listed: set[str]) -> tuple[str, str] | None:
    """(venue, "conference" or "journal") from what the authors wrote on arXiv; None when unsure. A workshop or a
    "Findings" volume is not the conference it is named after."""
    if re.search(r"workshop|findings|tutorial|demo track|under review|submitted", claim, re.I):
        return None
    for full in conferences.JOURNALS.values():
        if len(full) > 15 and full.lower() in claim.lower():
            return full, "journal"
    for token in TOKEN.findall(claim):
        upper = token.upper()
        if upper in NOT_VENUES:
            continue
        rank = table.acronyms.get(token.lower(), {}).get("rank")
        if upper in listed or (rank in ("A*", "A") and len(token) >= 3):
            return token, "conference"
    found = table.find(claim, "conference")
    return (found["name"], "conference") if found else None


def has_abstract(doc: dict) -> bool:
    return len(doc.get("bodyText", "")) > 300


def prepare(doc: dict, source: str, table: ranking.Ranks, listed: set[str]) -> dict | None:
    info = doc.setdefault("info", {})
    if info.get("kind") != "paper":
        return doc
    if NOT_A_PAPER.search(doc.get("title", "")):
        return None
    computer_science = source in ("dblp", "acl", "arxiv", "corpus") or bool(info.get("computerScience"))
    group = scope.group(doc["title"], doc.get("bodyText", "") if has_abstract(doc) else "", computer_science)
    if group is None:
        return None
    info["group"] = group
    if info.get("venue") == "arXiv" and info.get("acceptedAt"):
        if found := accepted_venue(info["acceptedAt"], table, listed):
            info["venue"], info["venueType"] = found
            info["claimed"] = True
    if len(doc.get("bodyText", "")) > ABSTRACT_CHARS:
        head, _, by_line = doc["bodyText"].rpartition("\n")
        doc["bodyText"] = f"{corpus.shorten(head, ABSTRACT_CHARS)}\n{by_line}" if head else doc["bodyText"][:ABSTRACT_CHARS]
    return doc


def rank(docs: list[dict], table: ranking.Ranks, scores: dict[str, float]) -> None:
    table.apply(docs, scores)
    for doc in docs:
        info = doc["info"]
        if info.get("kind") != "paper":
            continue
        # A short name that several conferences share must not borrow one of their ranks.
        if info.get("coreLookup") is False and str(info.get("rankBy", "")).startswith("CORE"):
            for name in ("rank", "rankBy", "tier"):
                info.pop(name, None)
        if "rank" not in info and info.get("listRank") in ranking.TIERS:
            info.update(rank=info["listRank"], rankBy=conferences.LIST_NAME, tier=ranking.TIERS[info["listRank"]])
        if info.get("claimed") and info.get("rankBy"):
            info["rankBy"] += " (theo tác giả ghi trên arXiv)"


def published(doc: dict) -> bool:
    info = doc["info"]
    return info.get("venue") not in (None, "", "arXiv") and info.get("venueType") != "repository"


def value(doc: dict) -> tuple:
    """Larger is kept first when there is not room for everything."""
    info = doc["info"]
    return (info.get("tier", 0), published(doc), has_abstract(doc), bool(info.get("pdfUrl")),
            doc.get("publishedAt", "")[:4], info.get("citations") or 0)


def select(papers: list[dict], room: int) -> list[dict]:
    """The best of each group within its share; preprints never more than their share. What a group does not
    fill goes to the others."""
    papers = sorted(papers, key=value, reverse=True)
    chosen: list[dict] = []
    taken, preprints = set(), 0

    def take(candidates, count: int) -> None:
        nonlocal preprints
        for doc in candidates:
            if count <= 0 or len(chosen) >= room:
                return
            if id(doc) in taken:
                continue
            preprint = not published(doc)
            if preprint and preprints >= room * PREPRINT_SHARE:
                continue
            preprints += preprint
            taken.add(id(doc))
            chosen.append(doc)
            count -= 1

    for group, share in SHARES.items():
        take((d for d in papers if d["info"]["group"] == group), int(room * share))
    take((d for d in papers if d["info"]["group"] == scope.IT), room)
    take(papers, room)
    return chosen


def write_compact(path: Path, documents: list[dict]) -> None:
    temporary = path.with_name(path.name + ".tmp")
    with temporary.open("w", encoding="utf-8") as file:
        file.write("[")
        for number, doc in enumerate(documents):
            doc["docId"] = number
            file.write(("," if number else "") + "\n" + json.dumps(doc, ensure_ascii=False, separators=(",", ":")))
        file.write("\n]\n")
    os.replace(temporary, path)


def build(store, limit: int = DEFAULT_LIMIT, out: Path = corpus.CORPUS, log=print, table: ranking.Ranks | None = None,
          scores=ranking.source_scores) -> Counter:
    table = table or ranking.load(log=log)
    entries = conferences.load()
    listed = {e["acronym"].upper() for e in entries if e["acronym"] and e["core"]}
    listed |= {name.upper() for name in conferences.FLAGSHIPS}

    records: dict[str, dict] = {}
    for source in ["corpus", *RAW_SOURCES]:
        rows = corpus.load(out) if source == "corpus" else store.read(source)
        count = 0
        for row in rows:
            # Conferences are written afresh from the list each time.
            if source == "corpus" and row.get("info", {}).get("kind") == "event":
                continue
            if doc := prepare(row, source, table, listed):
                corpus.add_once(records, doc)
                count += 1
        log(f"{source}: {count} bản ghi trong phạm vi")

    everything = list(records.values())
    papers = [d for d in everything if d["info"].get("kind") == "paper"]
    others = [d for d in everything if d["info"].get("kind") != "paper"]
    log(f"sau khi gộp trùng: {len(papers)} bài báo, {len(others)} hội nghị")
    rank(everything, table, {})
    chosen = select(papers, max(0, limit - len(others)))
    documents = chosen + others
    rank(documents, table, scores(documents, log=log))
    out.parent.mkdir(parents=True, exist_ok=True)
    write_compact(out, documents)
    corpus.write(out.with_name("venues.json"), table.venues())
    corpus.write(out.with_name("conferences.json"), conference_list(entries, table))

    counts = Counter(d["info"].get("kind") for d in documents)
    counts.update(scope.LABELS[d["info"]["group"]] for d in chosen)
    counts["có hạng"] = sum(1 for d in chosen if d["info"].get("rank"))
    counts["có PDF"] = sum(1 for d in chosen if d["info"].get("pdfUrl"))
    counts["bản nháp arXiv"] = sum(1 for d in chosen if not published(d))
    counts["tìm được"] = len(papers)
    return counts


def conference_list(entries: list[dict], table: ranking.Ranks) -> list[dict]:
    """What the app and the assistant show: the listed rank, and CORE's beside it where CORE knows the name."""
    out = []
    for entry in entries:
        row = {k: v for k, v in entry.items() if k not in ("booktitles", "core") and v not in ("", None)}
        if entry["core"] and (found := table.acronyms.get(entry["acronym"].lower())):
            row["coreRank"] = found["rank"]
        out.append(row)
    return sorted(out, key=lambda r: (r.get("deadline", "9999"), r["name"]))
