"""The scholar part of the harness: what a question about papers or conferences asks for, read by rules.

A 4B model is good at writing an answer from pages and poor at remembering which filter a sentence implies, so
what can be told from the words is not left to it: the kind of result, the year, the rank, "with PDF", the order,
and the conference calendar, which is answered straight from the list without any model."""
from __future__ import annotations

import datetime
import re
from dataclasses import dataclass, field

# "công trình" and "tạp chí" alone are a building site and a venue, "nghiên cứu sinh" is a person.
PAPER = re.compile(r"\b(?:bài báo|papers?|articles?|(?<!viện )(?<!tâm )(?<!phòng )nghiên cứu(?! sinh\b| viên\b))\b", re.I)
NEWS = re.compile(r"\b(?:tin|tin tức|vnexpress|tuổi trẻ|thanh niên|dân trí|vietnamnet|genk|tinhte)\b", re.I)
# Writing, translating or talking about one that is already there is not a search.
NOT_A_SEARCH = re.compile(r"\b(?:viết|soạn|dịch|sửa|tóm tắt|giải thích)\b|\bbài (?:báo )?(?:này|đó|đấy|trên|thứ)\b|"
                          r"\b(?:trên|ở) (?:google|youtube|facebook)\b", re.I)
CONFERENCE = re.compile(r"\b(?:hội nghị|hội thảo|conference)\b", re.I)
DEADLINE = re.compile(r"\b(?:deadline|hạn nộp|hạn gửi|hạn chót|hết hạn|còn hạn|nộp bài|call for papers|cfp)\b", re.I)
WHEN_WHERE = re.compile(r"\b(?:khi nào|bao giờ|ngày nào|ở đâu|tổ chức|diễn ra)\b", re.I)
RANKED = re.compile(r"(?<!\w)A\*|\b(?:hạng|rank) [ABC]\b|\bdanh sách hội (?:nghị|thảo)\b", re.I)

# "từ 2020 trở về sau" first, so that none of it is left behind to be read as the topic.
YEAR = re.compile(r"\b(?:(?:từ(?: năm)?\s+)?(20\d\d)\s+(?:đến nay|trở lại đây|trở về sau)\b|"
                  r"(?:từ(?: năm)?|sau(?: năm)?|since)\s+(20\d\d)\b|(?:trong )?năm (20\d\d|nay)\b)", re.I)
NEWEST = re.compile(r"\b(?:mới nhất|gần đây|mới đây|latest|recent|(?<=bài báo )mới|(?<=nghiên cứu )mới|(?<=paper )mới)\b", re.I)
CITED = re.compile(r"\b(?:(?:được )?trích dẫn nhiều(?: nhất)?|nhiều (?:lượt )?trích dẫn(?: nhất)?|most cited)\b", re.I)
PDF = re.compile(r"\b(?:(?:có|kèm)(?: theo)?(?: file| bản| link)? pdf|tải (?:về )?được|đọc được|miễn phí|open access)\b", re.I)
# The tiers of the engine: A* 8, Q1 7, A 6, Q2 5, B 4.
TIERS = [(re.compile(r"(?<!\w)A\*"), 8), (re.compile(r"\bQ1\b", re.I), 7),
         (re.compile(r"\b(?:(?:hạng|rank) A(?![\w*])|hạng cao\b|uy tín\b|chất lượng cao\b)", re.I), 6),
         (re.compile(r"\bQ2\b", re.I), 5), (re.compile(r"\b(?:hạng|rank) B\b", re.I), 4)]
# A question about what the research says, not a request to see the papers.
ASKS = re.compile(r"\b(?:là gì|thế nào|như nào|ra sao|tại sao|vì sao|cho thấy|nói gì|kết luận|có phải|bao nhiêu)\b", re.I)
OR_BETTER = re.compile(r"\b(?:trở lên|trở đi|hoặc cao hơn)\b", re.I)
ABOUT = re.compile(r"\b(?:về|liên quan (?:đến|tới)|chủ đề|đề tài|about)\s+", re.I)
# Words of the asking, dropped when nothing like "về" says where the topic starts.
FILLER = re.compile(r"\b(?:tìm(?: kiếm)?|cho|mình|tôi|giúp|với|mấy|vài|các|những|một số|liệt kê|xem|có|nào|"
                    r"bài báo|khoa học|papers?|nghiên cứu|articles?|hạng|rank|link|trong|lĩnh vực)\b", re.I)
TAIL = re.compile(r"(?:\s+(?:không|nhé|nha|đi|ạ|nào|và|hoặc|là|của|có|hạng|rank))+$|^(?:và|hoặc|là|của)\s+", re.I)


@dataclass
class Request:
    topic: str
    filters: dict = field(default_factory=dict)  # parameters of /api/search
    asks: bool = False  # wants an answer out of the papers, not the list of them

    @property
    def needs_english(self) -> bool:
        """The papers are in English: a Vietnamese topic is turned into English keywords first."""
        return not self.topic.isascii()


def paper_request(question: str, today: datetime.date | None = None) -> Request | None:
    """A search for papers with what the words say about them, or None when the question is not one."""
    if not PAPER.search(question) or NEWS.search(question) or NOT_A_SEARCH.search(question):
        return None
    year = (today or datetime.date.today()).year
    filters: dict = {"kind": "paper"}
    if found := YEAR.search(question):
        value = next(g for g in found.groups() if g)
        filters["yearFrom"] = year if value.lower() == "nay" else int(value)
    if tiers := [tier for pattern, tier in TIERS if pattern.search(question)]:
        filters["minTier"] = min(tiers)  # "Q1 hoặc A*" takes both
        # A quartile asked alone means that quartile: an A* conference paper is not a Q1 article.
        quartile = re.findall(r"\bQ[1-4]\b", question, re.I)
        if len(tiers) == 1 and len(quartile) == 1 and not OR_BETTER.search(question):
            filters["rank"] = quartile[0].upper()
    if PDF.search(question):
        filters["pdf"] = "true"
    if CITED.search(question):
        filters["sort"] = "citations"
    elif NEWEST.search(question):
        filters["sort"] = "date"
    # What became a filter leaves the sentence first: "từ 2020 trở về sau" has a "về" of its own.
    rest = question
    for pattern in (YEAR, NEWEST, CITED, PDF, OR_BETTER, *(p for p, _ in TIERS)):
        rest = pattern.sub(" ", rest)
    about = ABOUT.search(rest)
    topic = rest[about.end():] if about else FILLER.sub(" ", rest)
    topic = " ".join(re.sub(r"[?!.,:;\"“”()]", " ", topic).split())
    topic = TAIL.sub("", topic).strip()
    return Request(topic, filters, bool(ASKS.search(question))) if len(topic) >= 2 else None


def listed_reply(topic: str, filters: dict) -> str:
    """The one line above the list: what was searched and with which conditions."""
    said = [f"hạng {filters['rank']}" if "rank" in filters else
            {8: "hạng A*", 7: "từ Q1 trở lên", 6: "từ hạng A trở lên", 5: "từ Q2 trở lên", 4: "từ hạng B trở lên"}.get(filters.get("minTier")),
            "yearFrom" in filters and f"từ {filters['yearFrom']}",
            "pdf" in filters and "có PDF",
            {"date": "mới nhất trước", "citations": "nhiều trích dẫn trước"}.get(filters.get("sort"))]
    conditions = ", ".join(filter(None, said))
    return f"Bài báo về **{topic}**" + (f" ({conditions})" if conditions else "") + ":"


def facts(result: dict) -> str:
    """What the engine knows about a paper and its text may not say, as a line the answer can quote."""
    info = result.get("info") or {}
    if info.get("kind") != "paper":
        return ""
    year = str(result.get("publishedAt") or "")[:4]
    known = [info.get("venue") and f"Nơi đăng: {info['venue']}",
             info.get("rank") and f"Hạng {info['rank']}",
             year and f"Năm {year}",
             "Có PDF để đọc" if info.get("pdfUrl") else "Chưa có link PDF",
             info.get("citations") and f"{info['citations']} trích dẫn"]
    return " · ".join(filter(None, known)) + "\n"


VIETNAM = ("vietnam", "việt nam", "hà nội", "hanoi", "ho chi minh", "hcm", "đà nẵng", "da nang", "đà nẵng", "nha trang",
           "hue", "huế", "cần thơ", "vung tau", "vũng tàu", "quy nhon", "quy nhơn", "hải phòng", "hạ long", "phú quốc",
           "hưng yên", "cam ranh", "vinuniversity", "hcm-ute")


def is_conference_question(question: str) -> bool:
    """Worth looking at the calendar at all."""
    return bool(DEADLINE.search(question) or CONFERENCE.search(question)) and not (
        NEWS.search(question) or NOT_A_SEARCH.search(question))


def line(entry: dict, today: datetime.date) -> str:
    rank = f" (hạng {entry['rank']})" if entry.get("rank") else ""
    if deadline := entry.get("deadline"):
        left = (datetime.date.fromisoformat(deadline) - today).days
        when = f"hạn nộp **{'/'.join(reversed(deadline.split('-')))}**" + (
            " (đã hết hạn)" if left < 0 else " (hết hạn hôm nay)" if left == 0 else f" (còn {left} ngày)")
    else:
        when = "chưa ghi hạn nộp"
    where = " · ".join(v for v in (entry.get("place"), entry.get("dates")) if v)
    name = entry.get("acronym") or entry["name"]
    year = f" {entry['year']}" if entry.get("acronym") and entry.get("year") else ""
    return f"- **{name}{year}**{rank}: {when}" + (f" · {where}" if where else "") + f"\n  {entry['link']}"


def conference_answer(question: str, entries: list[dict], today: datetime.date | None = None, limit: int = 8) -> str:
    """The reply to "SIGIR hạn nộp khi nào?" or "hội nghị hạng A nào ở Việt Nam sắp hết hạn?", or "" when the
    question is not about the calendar or names nothing the list could answer."""
    if not is_conference_question(question):
        return ""
    today = today or datetime.date.today()
    lower = question.lower()
    upcoming = lambda e: (e.get("deadline") or "") >= today.isoformat()
    named = [e for e in entries if e.get("acronym")
             and re.search(rf"(?<![\w-]){re.escape(e['acronym'].lower())}(?![\w-])", lower)]
    if named and (DEADLINE.search(question) or CONFERENCE.search(question) and WHEN_WHERE.search(question)):
        chosen = [e for e in named if upcoming(e)] or sorted(named, key=lambda e: e.get("deadline", ""))[-2:]
        return "\n".join(line(e, today) for e in chosen[:limit])
    # Without a name it has to be a conference and what one asks of a calendar: "hết hạn" alone may be a passport.
    if named or PAPER.search(question) and not DEADLINE.search(question) or not (
            CONFERENCE.search(question) and (DEADLINE.search(question) or RANKED.search(question))):
        return ""
    chosen = [e for e in entries if upcoming(e)]
    if "A*" in question:
        chosen = [e for e in chosen if e.get("rank") == "A*"]
    elif found := re.search(r"\b(?:hạng|rank) ([ABC])\b", question, re.I):
        chosen = [e for e in chosen if e.get("rank") == found[1].upper()]
    cities = [c for c in VIETNAM if c in lower]
    if cities:
        wanted = VIETNAM if cities[0] in ("việt nam", "vietnam") else cities
        chosen = [e for e in chosen if any(c in e.get("place", "").lower() for c in wanted)]
    if not chosen:
        return "Trong danh sách mình theo dõi không có hội nghị nào còn hạn nộp khớp với điều kiện đó."
    chosen.sort(key=lambda e: e["deadline"])
    head = f"{len(chosen)} hội nghị còn hạn nộp, gần nhất trước:" if len(chosen) > limit else "Hội nghị còn hạn nộp:"
    tail = "\nXem đủ ở tab **Hội nghị**." if len(chosen) > limit else ""
    return head + "\n" + "\n".join(line(e, today) for e in chosen[:limit]) + tail
