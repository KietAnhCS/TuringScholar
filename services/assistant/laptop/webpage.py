"""The parts of the top search results that answer the question, read from the pages themselves."""
from __future__ import annotations

import ipaddress
import math
import re
import socket
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import zlib
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from html.parser import HTMLParser
from pathlib import Path

import pagestore
from pagestore import fold

sys.path.append(str(Path(__file__).resolve().parents[3]))  # the crawler's name and rules are used here too
from ml.crawler.polite import REFUSALS, ROBOTS_BYTES, Robots, host_key
from ml.crawler.settings import USER_AGENT

STOP_WORDS = set("là gì của và có không cho với các những một cách nào thế về ở tại trong này đó như bao nhiêu hôm nay "
                 "mới nhất làm sao để khi thì được ra vào".split())
BLOCKS = {"p", "h1", "h2", "h3", "li", "td", "th", "tr", "div", "br", "section", "article", "blockquote", "figcaption"}
HIDDEN = {"script", "style", "noscript", "svg", "nav", "footer", "form", "button", "select", "template", "aside", "iframe"}
MAX_BYTES = 1_500_000


CELL, IN_CELL, HEAD, ITEM, LINK, END = "\x1c", "\x1d", "\x1e", "\x1f", "\x02", "\x03"  # marks inside the text while it is taken apart
MARKS = re.compile(r"[\x02\x03\x1c-\x1f]")
BOXES = {"div", "section", "ul", "ol", "table"}
# Boxes around the article, by the names Vietnamese news sites give them.
ASIDE = re.compile(r"(?:^|[\s_-])(?:related|relate|lien-?quan|tin-?khac|tin-?moi|doc-?nhieu|xem-?them|comments?|binh-?luan|breadcrumbs?|menu|navbar|sidebar|social|share|banner|quang-?cao|popup|newsletter)(?:$|[\s_-])", re.I)


class _Text(HTMLParser):
    def __init__(self, strict: bool):
        super().__init__(convert_charrefs=True)
        self.parts, self.hidden, self.strict, self.cells, self.link = [], [], strict, 0, False

    def handle_starttag(self, tag, attrs):
        named = " ".join(v or "" for k, v in attrs if k in ("class", "id")) if tag in BOXES else ""
        if tag in HIDDEN or tag in BOXES and (self.hidden or self.strict and ASIDE.search(named)):
            self.hidden.append(tag)
        elif self.hidden:
            return
        elif tag == "a":
            self.link = True
        elif tag in ("td", "th"):
            self.cells += 1
            self.parts.append(CELL)
        elif tag == "tr":
            self.cells = 0
            self.parts.append("\n")
        elif tag in BLOCKS:
            self.parts.append(IN_CELL if self.cells else "\n" + (HEAD if tag in ("h1", "h2", "h3") else ITEM if tag == "li" else ""))

    def handle_endtag(self, tag):
        if tag in self.hidden:  # also closes tags left open inside it
            del self.hidden[len(self.hidden) - 1 - self.hidden[::-1].index(tag):]
        elif self.hidden:
            return
        elif tag == "a":
            self.link = False
        elif tag in ("tr", "table"):
            self.cells = 0
            self.parts.append("\n")
        elif tag in BLOCKS and tag not in ("td", "th"):
            self.parts.append(IN_CELL if self.cells else "\n")

    def handle_data(self, data):
        if not self.hidden:
            data = " ".join(MARKS.sub(" ", data).split("\n"))  # a line break in the source is only a space
            self.parts.append(f"{LINK}{data}{END}" if self.link else data)


def _lines(html: str, strict: bool) -> list[str]:
    parser = _Text(strict)
    parser.feed(html)
    kept = []  # (text, is a heading)
    for raw in "".join(parser.parts).split("\n"):
        linked = sum(len(t.strip()) for t in re.findall(f"{LINK}([^{END}]*){END}", raw))
        raw = re.sub(f"[{LINK}{END}]", "", raw)
        cells = [c for c in (" ".join(c.replace(IN_CELL, " ").split()) for c in raw.split(CELL)) if c]
        if CELL in raw and len(raw) > 600:  # a table used for layout, with the article inside
            kept += [(t, False) for t in (" ".join(t.split()) for t in re.split(f"[{CELL}{IN_CELL}]", raw)) if len(t) >= 40]
            continue
        text = " ".join(MARKS.sub(" ", " | ".join(cells)).split())
        head = HEAD in raw
        least = 4 if head or len(cells) > 1 else 15 if ITEM in raw else 40  # shorter lines are menus and buttons
        if len(text) >= least and not (strict and linked > 0.6 * len(text)):  # nothing but a link: a menu or another article
            kept.append((text, head))
    # A heading with nothing under it is another article's title.
    lines = [t for i, (t, head) in enumerate(kept) if not head or any(not h for _, h in kept[i + 1:i + 3])]
    return list(dict.fromkeys(lines))


def paragraphs(html: str) -> list[str]:
    """The article: paragraphs, headings, list items, and table rows as "cell | cell"."""
    lines = _lines(html, True)
    return lines if sum(map(len, lines)) >= 200 else max(lines, _lines(html, False), key=lambda found: sum(map(len, found)))


STAMP = r"(\d{4}-\d\d-\d\d(?:[T ]\d\d:\d\d(?::\d\d)?(?:\.\d+)?(?:Z|[+-]\d\d:?\d\d)?)?)"
STAMPS = [re.compile(p, re.I) for p in (
    rf"""(?:article:published_time|datePublished|pubdate)["'][^>{{}}]{{0,60}}?["']{STAMP}""",
    rf"""content=["']{STAMP}[^>]{{0,60}}(?:article:published_time|datePublished|pubdate)""",
    rf"""</h1>.{{0,3000}}?<time[^>]{{0,200}}datetime=["']{STAMP}""")]
WRITTEN = re.compile(r"(?:thứ \w+|chủ nhật),?\s*(?:ngày\s*)?(\d{1,2})[/-](\d{1,2})[/-](\d{4})|\b(\d{1,2})[/-](\d{1,2})[/-](\d{4})[\s,|-]*\d{1,2}[:h]\d\d", re.I)


def published(html: str) -> str:
    """The day the article came out in Vietnam, as one line to read, or ""."""
    for pattern in STAMPS:
        if (match := pattern.search(html[:400_000])) and (time := pagestore.moment(match[1])):
            return pagestore.day_line(time)
    # Some sites only print it, near the title: "Thứ sáu, 25/12/2026, 08:30 (GMT+7)".
    title = re.search(r"<h1\b", html, re.I)
    near = re.sub(r"<[^>]*>", " ", html[max(0, title.start() - 1500):title.start() + 4000]) if title else ""
    if match := WRITTEN.search(near):
        day, month, year = (int(n) for n in match.groups() if n)
        return pagestore.day_line(pagestore.moment(f"{year:04}-{month:02}-{day:02}"))
    return ""


def public_host(url: str) -> bool:
    """Only ordinary web servers: a result must not make the assistant call something inside this network."""
    parts = urllib.parse.urlsplit(url)
    if parts.scheme not in ("http", "https") or not parts.hostname:
        return False
    try:
        return all(ipaddress.ip_address(info[4][0]).is_global for info in socket.getaddrinfo(parts.hostname, None))
    except (OSError, ValueError):
        return False


class _SafeRedirect(urllib.request.HTTPRedirectHandler):
    def __init__(self, rules: bool):
        self.rules = rules

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        if public_host(newurl) and (not self.rules or allowed(newurl)):
            return super().redirect_request(req, fp, code, msg, headers, newurl)


def _get(url: str, rules: bool = True, timeout: float = 4):
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT, "Accept": "text/html"})
    return urllib.request.build_opener(_SafeRedirect(rules)).open(request, timeout=timeout)


ROBOTS_AGE, ROBOTS_RETRY = 24 * 3600, 300  # seconds; the second one after a site gave no usable answer
PAUSE, LONGEST_WAIT = 1.1, 3.0  # seconds between two pages of one site; a site that asks for more is not read live
_robots: dict[str, tuple[float, Robots | None]] = {}
_turns: dict[str, float] = {}  # site -> when its next page may be asked for
_turn_lock = threading.Lock()


def allowed(url: str) -> bool:
    """Does the site's robots.txt let this program read the page? The same rules as the crawler's (RFC 9309)."""
    parts = urllib.parse.urlsplit(url)
    origin = f"{parts.scheme}://{parts.netloc.lower()}"
    until, rules = _robots.get(origin, (0.0, None))
    if time.monotonic() >= until:
        try:
            with _get(origin + "/robots.txt", rules=False, timeout=3) as response:
                rules = Robots(response.read(ROBOTS_BYTES).decode("utf-8-sig", "replace"))
        except urllib.error.HTTPError as error:  # no such file: everything is allowed; refused or broken: nothing is
            rules = Robots() if 400 <= error.code < 500 and error.code not in (*REFUSALS, 429) else None
        except Exception:
            rules = None
        _robots[origin] = (time.monotonic() + (ROBOTS_AGE if rules else ROBOTS_RETRY), rules)
    return rules is not None and rules.allowed(url)


def wait_turn(url: str) -> bool:
    """Waits until the site may be asked again; False when that takes too long for somebody who is waiting."""
    parts = urllib.parse.urlsplit(url)
    rules = _robots.get(f"{parts.scheme}://{parts.netloc.lower()}", (0.0, None))[1]
    pause, now = max(PAUSE, rules.delay if rules else 0), time.monotonic()
    with _turn_lock:
        start = max(now, _turns.get(host_key(url), 0.0))
        if start - now > LONGEST_WAIT:
            return False
        _turns[host_key(url)] = start + pause
    time.sleep(start - now)
    return True


def fetch(url: str, question: str = "") -> list[str]:
    """The crawler's copy while it is good enough for the question, else the page itself, else an older copy."""
    return pagestore.lookup(url, question) or download(url) or pagestore.lookup(url, question, any_age=True)


def download(url: str) -> list[str]:
    if not public_host(url) or not allowed(url) or not wait_turn(url):
        return []
    try:
        with _get(url) as response:
            if "html" not in response.headers.get("Content-Type", ""):
                return []
            charset = response.headers.get_content_charset() or "utf-8"
            body = response.read(MAX_BYTES)
            if body[:2] == b"\x1f\x8b":  # some sites compress without being asked
                body = zlib.decompressobj(31).decompress(body, 4 * MAX_BYTES)
            html = body.decode(charset, errors="replace")
            lines, day = paragraphs(html), published(html)
            return [day, *lines] if day and lines else lines
    except Exception:  # a page that cannot be read only means its snippet is used instead
        return []


def terms(text: str) -> list[str]:
    return [w for w in re.findall(r"\w+", re.sub(r"<[^>]+>", "", text).lower()) if w not in STOP_WORDS]


def coverage(query: str, text: str) -> tuple[float, float]:
    """Share of the query's words, and of its word pairs, found in the text. A Vietnamese word is often two
    syllables, so pairs tell "Nha Trang" from "Đoan Trang"."""
    wanted, have = terms(query), terms(text)
    if query.isascii():
        wanted, have = [fold(w) for w in wanted], [fold(w) for w in have]
    if not wanted:
        return 1.0, 1.0
    single = len(set(wanted) & set(have)) / len(set(wanted))
    pairs = set(zip(wanted, wanted[1:]))
    return single, len(pairs & set(zip(have, have[1:]))) / len(pairs) if pairs else single


def relevant(query: str, results: list[dict]) -> list[dict]:
    """Drop pages that only share stray words with the query: the index is small and always returns something.
    A page the search engine found by its meaning stays, even when it uses other words."""
    kept = []
    for r in results:
        single, pairs = coverage(query, f"{r['title']} {r['snippet'] or ''}")
        if r.get("similarity") or (single >= 0.6 and pairs >= 0.45):
            kept.append(r)
    return kept


PIECE = 450  # characters; a longer paragraph is taken apart at its sentences
BLOCK = 1000  # a list or table up to this long is kept whole


def is_heading(line: str) -> bool:
    return len(line) <= 120 and " | " not in line and line[-1:] not in ".!?…;,\"”"


def cut(line: str) -> list[str]:
    if len(line) <= PIECE:
        return [line]
    found = [""]
    for sentence in re.split(r"(?<=[.!?…])\s+", line):
        for part in [sentence[i:i + PIECE] for i in range(0, len(sentence), PIECE)]:
            if found[-1] and len(found[-1]) + len(part) >= PIECE:
                found.append(part)
            else:
                found[-1] = f"{found[-1]} {part}".strip()
    return found


def chunks(lines: list[str]) -> tuple[list[tuple[int, str]], list[tuple[list[int], list[int]]]]:
    """-> (units, chunks): units are (line number, text); a chunk is (units above it that explain it, its own units).
    What explains a paragraph is its heading, and for a part of a long table the header row."""
    units, found, above, i = [], [], [], 0

    def add(line: int) -> list[int]:
        start = len(units)
        units.extend((line, piece) for piece in cut(lines[line]))
        return list(range(start, len(units)))

    while i < len(lines):
        end = i
        if " | " in lines[i]:
            while end < len(lines) and " | " in lines[end]:
                end += 1
        else:
            while end < len(lines) and is_heading(lines[end]):
                end += 1
            if end - i < 3 and end < len(lines) and end > i:  # one or two short lines are headings, more are a list
                above = [u for line in range(i, end) for u in add(line)]
                i = end
                continue
        if end - i < 2:
            found += [(above, [u]) for u in add(i)]
            i += 1
            continue
        block, size, top = [], 0, above
        for line in range(i, end):
            new = add(line)
            if block and size + len(lines[line]) > BLOCK:
                found.append((top, block))
                if " | " in lines[i]:
                    top = [*above, found[-1][1][0]] if top is above else top
                block, size = [], 0
            block += new
            size += len(lines[line]) + 1
        found.append((top, block))
        above, i = [], end
    return units, found


COUNT = re.compile(r"\b(?:bao nhieu|may|gia|ti so|ty so|bao lau|muc)\b")
WHEN = re.compile(r"\b(?:khi nao|luc nao|hom nao|ngay nao|nam nao|thang nao|bao gio|ngay may|may gio)\b")


def bm25(query: str, texts: list[str]) -> list[float]:
    """Okapi BM25 over words and word pairs, among the passages of one page."""
    ascii_only = query.isascii()

    def tokens(text: str) -> list:
        words = terms(fold(text) if ascii_only else text)
        return [*words, *zip(words, words[1:])]

    wanted, documents = set(tokens(query)), [tokens(t) for t in texts]
    average = sum(map(len, documents)) / (len(documents) or 1) or 1
    counts = [Counter(t for t in d if t in wanted) for d in documents]
    spread = Counter(t for c in counts for t in c)
    weight = {t: math.log(1 + (len(texts) - n + 0.5) / (n + 0.5)) for t, n in spread.items()}
    return [sum(weight[t] * n * 2.2 / (n + 1.2 * (0.25 + 0.75 * len(d) / average)) for t, n in c.items()) for c, d in zip(counts, documents)]


def passages(query: str, lines: list[str], limit: int = 2200) -> str:
    """The date, the opening and the paragraphs that answer the question, in reading order, each under its heading."""
    first = [lines[0]] if lines and lines[0].startswith("Bài đăng ngày ") else []
    units, found = chunks([line for line in lines[len(first):] if line.strip()])
    text = [" ".join(units[u][1] for u in [*above, *own]) for above, own in found]
    scores, asked = bm25(query, text), fold(query)
    for i, t in enumerate(text):
        if WHEN.search(asked) and re.search(r"\d[/-]\d|\b(?:ngày|tháng|năm|lúc) \d", t) or COUNT.search(asked) and re.search(r"\d", t):
            scores[i] *= 1.3
    # An answer often follows the sentence that names its subject.
    scores = [s + 0.3 * max(scores[max(0, i - 1):i], default=0) for i, s in enumerate(scores)]
    best = sorted((i for i in range(len(found)) if scores[i] > 0), key=lambda i: -scores[i])
    opening = [0] if found and sum(len(units[u][1]) for u in found[0][1]) <= limit // 3 else []
    left, chosen = limit - sum(len(line) + 1 for line in first), set()
    for i in [*best[:1], *opening, *best[1:], *range(len(found))]:
        new = {*found[i][0], *found[i][1]} - chosen
        size = sum(len(units[u][1]) + 1 for u in new)
        if size <= left + 1:
            chosen |= new
            left -= size
    if not chosen and units:  # nothing fits whole
        own = found[(best or [0])[0]][1]
        return "\n".join([*first, "\n".join(units[u][1] for u in own)[:max(left, 0)]])
    out = "\n".join(first)
    for u in sorted(chosen):
        joined = u - 1 in chosen and units[u - 1][0] == units[u][0]
        out += (" " if joined else "\n" if out else "") + units[u][1]
    return out


def harmless(text: str) -> str:
    """No tag in it works any more: a page must not close <trang> or write the marks that begin another speaker's turn."""
    return re.sub(r"<(?=[/|!a-zA-Z])", "‹", text)


def read_results(query: str, results: list[dict], pages: int = 3) -> list[str]:
    """One text per result, for the first few: the page's own words, or what the search engine kept of it when it
    cannot be read."""
    top = results[:pages]
    with ThreadPoolExecutor(len(top) or 1) as pool:
        # A publisher's page is often closed; the engine already holds the abstract of a paper.
        texts = list(pool.map(lambda r: "" if is_paper(r) else passages(query, fetch(r["url"], query)), top))
    return [harmless(about_paper(r) + (text if len(text) > 200 else kept(r))) for r, text in zip(top, texts)]


def is_paper(result: dict) -> bool:
    if (result.get("info") or {}).get("kind") == "paper":
        return True
    return urllib.parse.urlsplit(result["url"]).hostname in ("doi.org", "arxiv.org")


def about_paper(result: dict) -> str:
    """One line of what is known about a paper: authors, venue, year, rank, citations."""
    info = result.get("info") or {}
    if info.get("kind") != "paper":
        return ""
    authors = info.get("authors") or []
    parts = [", ".join(authors[:3]) + (" và cộng sự" if len(authors) > 3 else ""), info.get("venue"),
             (result.get("publishedAt") or "")[:4],
             f"hạng {info['rank']} ({info.get('rankBy', '')})" if info.get("rank") else "",
             f"{info['citations']} lượt trích dẫn" if info.get("citations") else ""]
    return "Bài báo khoa học: " + " · ".join(p for p in parts if p) + "\n"


def kept(result: dict) -> str:
    parts = result.get("passages") or [result.get("summary") or re.sub(r"<[^>]+>", "", result["snippet"] or "")]
    return "\n".join(p for p in (result.get("day"), *parts) if p)
