"""Articles the crawler already read and cleaned, so that a question need not wait for the site.

A copy is served only while it is as good as the page itself:
- a question about now (prices, weather, scores, "hôm nay", "mới nhất"): copies made in the last 30 minutes;
- an article copied a day or more after it came out no longer changes: 30 days;
- one copied on its first day may still be edited: 3 hours.
Undated pages, listing pages and live reports are never stored.
"""
from __future__ import annotations

import os
import re
import sqlite3
import unicodedata
import urllib.parse
import zlib
from contextlib import closing
from datetime import datetime, timedelta, timezone
from pathlib import Path

PATH = Path(os.environ.get("LIFEMATE_PAGES") or Path(__file__).resolve().parents[3] / "ml" / "crawler" / "data" / "pages.sqlite")
VERSION = 1
VIETNAM = timezone(timedelta(hours=7))
NOW_AGE, NEW_AGE, SETTLED_AGE = timedelta(minutes=30), timedelta(hours=3), timedelta(days=30)
SETTLES = timedelta(days=1)
TRACKING = re.compile(r"utm_\w+|fbclid|gclid|gbraid|wbraid|zarsrc|zalo\w*|mc_[ce]id|igshid|_ga|_gl|ref|ref_src|source|src|vn_\w+", re.I)
NOW_WORDS = re.compile(r"\b(?:hom nay|bay gio|luc nay|hien (?:tai|nay|gio)|moi (?:nhat|day)|vua xong|(?:sang|trua|chieu|toi|dem|tuan|thang) nay|"
                       r"ngay mai|cuoi tuan|thoi tiet|nhiet do|ti gia|ty gia|ti so|ty so|truc tiep|lich thi dau|bang xep hang|xo so|"
                       r"gia (?:vang|bac|xang|dau|usd|do|dien|ca phe|lua|gao|heo|bitcoin|btc|co phieu|ve|nha|dat|xe|bao nhieu))\b")


def fold(text: str) -> str:
    """Lower case without accents: many people type "gia vang hom nay"."""
    text = unicodedata.normalize("NFD", text.lower().replace("đ", "d"))
    return "".join(c for c in text if not unicodedata.combining(c))


def about_now(question: str) -> bool:
    price = re.search(r"(?<!đánh )\bgiá\b(?! trị)", unicodedata.normalize("NFC", question.lower()))
    return bool(price or NOW_WORDS.search(fold(question)))


def key(url: str) -> str:
    """The same for every way of writing one page's address."""
    parts = urllib.parse.urlsplit(url.strip())
    host = (parts.hostname or "").removeprefix("www.")
    port = f":{parts.port}" if parts.port not in (None, 80, 443) else ""
    query = sorted(p for p in urllib.parse.parse_qsl(parts.query, keep_blank_values=True) if not TRACKING.fullmatch(p[0]))
    path = urllib.parse.unquote(parts.path).rstrip("/")
    return host + port + path + ("?" + urllib.parse.urlencode(query) if query else "")


def moment(text: str) -> datetime | None:
    """An ISO time; without an offset it is Vietnamese time."""
    try:
        time = datetime.fromisoformat(text.strip())
        return time if time.tzinfo else time.replace(tzinfo=VIETNAM)
    except (AttributeError, ValueError):
        return None


def day_line(time: datetime | None) -> str:
    return f"Bài đăng ngày {time.astimezone(VIETNAM):%d/%m/%Y}" if time else ""


def fresh(published: datetime, fetched: datetime, now: datetime, question: str = "") -> bool:
    age = now - fetched
    if age < timedelta(minutes=-5) or published > now + timedelta(minutes=5):  # a wrong clock: nothing can be said about it
        return False
    if about_now(question):
        return age <= NOW_AGE
    return age <= (SETTLED_AGE if fetched - published >= SETTLES else NEW_AGE)


def lookup(url: str, question: str = "", any_age: bool = False, path: Path | None = None, now: datetime | None = None) -> list[str]:
    """The article's paragraphs under its publication line; [] when there is no copy good enough for the question.
    `any_age` is for when the site does not answer: the date line then tells how old the news is."""
    path = Path(path or PATH)
    try:
        if not path.is_file():
            return []
        # Closed at once: on Windows the crawler cannot replace a file that is open. Immutable: never edited in place.
        with closing(sqlite3.connect(f"{path.resolve().as_uri()}?mode=ro&immutable=1", uri=True)) as db:
            if db.execute("PRAGMA user_version").fetchone()[0] != VERSION:
                return []
            row = db.execute("SELECT published_at, fetched_at, body FROM pages WHERE key = ?", (key(url),)).fetchone()
        if not row:
            return []
        published, fetched = moment(row[0]), moment(row[1])
        if not published or not fetched:
            return []
        if not fresh(published, fetched, now or datetime.now(timezone.utc), question) and (not any_age or about_now(question)):
            return []
        lines = zlib.decompress(row[2]).decode().split("\n")
        return [day_line(published), *lines]
    except (sqlite3.Error, OSError, ValueError, TypeError, OverflowError, zlib.error):
        return []
