"""Ranks of journals and conferences.

Conferences: CORE (A*, A, B, C), downloaded from the CORE portal.
Journals: SCImago Journal Rank (Q1 to Q4, built on Scopus data). SCImago refuses automatic downloads, so open
https://www.scimagojr.com/journalrank.php, press "Download data", and leave the file in Downloads (or put it in
services/search/data/scholar/ranks). The next run finds it.

Without a rank a journal still gets a score: OpenAlex's mean citations of its last two years' articles.
"""
from __future__ import annotations

import csv
import re
from pathlib import Path

import httpx

from ml.crawler.settings import USER_AGENT
from ml.scholar.corpus import DATA, plain

RANKS = DATA / "ranks"
CORE_URL = "https://portal.core.edu.au/conf-ranks/?search=&by=all&source=ICORE2026&do=Export"
SOURCES_URL = "https://api.openalex.org/sources"
# Best first. A* leads; a Q1 journal stands above an A conference, and so on down.
TIERS = {"A*": 8, "Q1": 7, "A": 6, "Q2": 5, "B": 4, "Q3": 3, "C": 2, "Q4": 1}
SCORE_SJR, SCORE_OPENALEX = "SJR", "Trích dẫn TB 2 năm"
CONFERENCE_WORDS = re.compile(r"conference|symposium|workshop|proceedings|meeting|congress|convention", re.I)
NOISE = re.compile(r"\b(?:\d{4}|\d+(?:st|nd|rd|th)|first|second|third|annual|proceedings|of|the|on|in|for|and|ieee|acm|"
                   r"cvf|ifip|usenix|international)\b", re.I)


def key(name: str) -> str:
    """A venue name without years, edition numbers and publisher words, for matching."""
    name = re.sub(r"\([^)]*\)", " ", name.replace("&", " and "))
    return " ".join(re.findall(r"[a-z0-9]+", NOISE.sub(" ", name.lower())))


class Ranks:
    def __init__(self):
        self.conferences: dict[str, dict] = {}  # by name key
        self.acronyms: dict[str, dict] = {}
        self.issns: dict[str, dict] = {}
        self.journals: dict[str, dict] = {}
        self.sjr_name = ""

    def add_core(self, path: Path) -> None:
        with path.open(encoding="utf-8-sig", newline="") as file:
            for row in csv.reader(file):
                if len(row) < 5 or row[4] not in TIERS:
                    continue
                entry = {"name": plain(row[1]), "acronym": row[2].strip(), "type": "conference", "rank": row[4],
                         "rankBy": f"CORE {row[3].strip()}"}
                self.conferences[key(entry["name"])] = entry
                acronym = entry["acronym"].lower()
                if acronym and TIERS[entry["rank"]] > TIERS.get(self.acronyms.get(acronym, {}).get("rank"), 0):
                    self.acronyms[acronym] = entry

    def add_sjr(self, path: Path) -> None:
        year = re.search(r"20\d\d", path.name)
        self.sjr_name = f"SCImago SJR {year[0]}" if year else "SCImago SJR"
        with path.open(encoding="utf-8-sig", newline="") as file:
            for row in csv.DictReader(file, delimiter=";"):
                quartile, title = row.get("SJR Best Quartile") or "", plain(row.get("Title"))
                if not title or row.get("Type", "journal") != "journal":
                    continue
                score = (row.get("SJR") or "").replace(".", "").replace(",", ".")
                entry = {"name": title, "type": "journal", "rankBy": self.sjr_name}
                if quartile in TIERS:
                    entry["rank"] = quartile
                if re.fullmatch(r"\d+(\.\d+)?", score):
                    entry["score"] = float(score)
                    entry["scoreName"] = SCORE_SJR
                self.journals[key(title)] = entry
                for issn in re.findall(r"[0-9]{7}[0-9Xx]", row.get("Issn") or ""):
                    self.issns[issn.upper()] = entry

    def conference(self, venue: str) -> dict | None:
        if found := self.conferences.get(key(venue)):
            return found
        for acronym in re.findall(r"\(([A-Za-z][A-Za-z0-9&*\-/ ]{1,14}?)(?:\s*['’]?\d{2,4})?\)", venue):
            if found := self.acronyms.get(acronym.strip().lower()):
                return found
        return self.acronyms.get(venue.strip().lower())

    def find(self, venue: str, venue_type: str = "", issns: list[str] | None = None) -> dict | None:
        """The rank of a venue, or None. A journal is found by its ISSN first."""
        for issn in issns or []:
            if found := self.issns.get(issn.replace("-", "").upper()):
                return found
        if not venue or venue.lower() in ("arxiv", "arxiv (cornell university)"):
            return None
        if venue_type == "journal":
            return self.journals.get(key(venue))
        if venue_type == "conference" or CONFERENCE_WORDS.search(venue):
            return self.conference(venue)
        return self.journals.get(key(venue)) or (self.conference(venue) if not venue_type else None)

    def apply(self, docs: list[dict], scores: dict[str, float] | None = None) -> int:
        """Writes rank, score and tier into every paper; returns how many have a rank."""
        ranked = 0
        for doc in docs:
            info = doc.get("info") or {}
            if info.get("kind") != "paper":  # a conference keeps the rank of the list
                continue
            for name in ("rank", "rankBy", "score", "scoreName", "tier"):
                info.pop(name, None)
            found = self.find(info.get("venue", ""), info.get("venueType", ""), info.get("issn"))
            if found:
                info.update({k: found[k] for k in ("rank", "rankBy", "score", "scoreName") if k in found})
            if "score" not in info and (score := (scores or {}).get(info.get("sourceId", ""))):
                info["score"], info["scoreName"] = round(score, 2), SCORE_OPENALEX
            if info.get("rank"):
                info["tier"] = TIERS[info["rank"]]
                ranked += 1
        return ranked

    def venues(self) -> list[dict]:
        """Every venue of the two tables, best first."""
        entries = {id(e): e for e in [*self.conferences.values(), *self.journals.values()] if e.get("rank")}
        return sorted(entries.values(), key=lambda e: (-TIERS[e["rank"]], -e.get("score", 0), e["name"]))


def sjr_file(folders: list[Path] | None = None) -> Path | None:
    """The newest SCImago download."""
    folders = folders or [RANKS, Path.home() / "Downloads"]
    found = [p for folder in folders if folder.is_dir() for p in folder.glob("scimagojr*.csv")]
    return max(found, key=lambda p: p.stat().st_mtime, default=None)


def load(client: httpx.Client | None = None, log=print) -> Ranks:
    ranks = Ranks()
    core = RANKS / "core.csv"
    if not core.is_file():
        try:
            response = (client or httpx.Client(headers={"User-Agent": USER_AGENT}, timeout=60)).get(CORE_URL)
            response.raise_for_status()
            RANKS.mkdir(parents=True, exist_ok=True)
            core.write_bytes(response.content)
        except httpx.HTTPError as error:
            log(f"Không tải được bảng CORE: {error}")
    if core.is_file():
        ranks.add_core(core)
    if sjr := sjr_file():
        ranks.add_sjr(sjr)
        log(f"Bảng tạp chí: {sjr}")
    else:
        log("Chưa có bảng SCImago (Q1–Q4): tải ở https://www.scimagojr.com/journalrank.php, nút Download data.")
    return ranks


def source_scores(docs: list[dict], client: httpx.Client | None = None, log=print) -> dict[str, float]:
    """OpenAlex's two-year mean citedness of every journal in the corpus, 50 per request."""
    wanted = sorted({d["info"]["sourceId"] for d in docs
                     if d.get("info", {}).get("venueType") == "journal" and d["info"].get("sourceId")})
    client = client or httpx.Client(headers={"User-Agent": USER_AGENT}, timeout=40)
    scores: dict[str, float] = {}
    for start in range(0, len(wanted), 50):
        try:
            response = client.get(SOURCES_URL, params={"filter": "ids.openalex:" + "|".join(wanted[start:start + 50]),
                                                       "per_page": 50, "select": "id,summary_stats"})
            response.raise_for_status()
            for source in response.json()["results"]:
                scores[source["id"].rsplit("/", 1)[-1]] = (source.get("summary_stats") or {}).get("2yr_mean_citedness") or 0
        except (httpx.HTTPError, ValueError, KeyError) as error:
            log(f"OpenAlex sources: {error}")
            break
    return scores
