"""Nothing is stated as fact unless a source says it: which questions must be looked up, and a check of every sentence."""
from __future__ import annotations

import re
import unicodedata

# Writing, code, sums, translation, explaining an idea: the model's own work, nothing to look up.
TASK = re.compile(r"^(?:\W*(?:hãy|giúp|nhờ|bạn|cho|mình|tôi|em|anh|chị|t|ơi|làm ơn|với)\W+)*(?:viết|soạn|dịch|sửa|kể|tính|giải thích|gợi ý|lập|vẽ|đặt tên|"
                  r"tóm tắt|so sánh|code|hướng dẫn|cách|làm sao|làm thế nào|khuyên|tư vấn|phân tích)\b|\blà gì\W*$|\bnghĩa là\b|\bbạn (?:là|tên|làm được|có thể)\b")
# About the speaker's own life: no web page knows it, so searching would only find something unrelated.
PERSONAL = re.compile(r"\b(?:của|nhà|mẹ|bố|ba|vợ|chồng|lớp|trường|công ty) (?:mình|tôi|tao|em|t|tui)\b|\b(?:mật khẩu|wifi)\b")
TALK = re.compile(r"\bbạn (?:thấy|nghĩ|có|khoẻ|khỏe|thích)\b|\bnên\b|\b(?:buồn|chán|mệt|vui) (?:quá|ghê|thật)\b|\bvới ai\b")
FACT = re.compile(r"^còn\b|\b(?:bao nhiêu|bao lâu|mấy|ai|khi nào|lúc nào|hôm nào|ngày nào|năm nào|bao giờ|ở đâu|chỗ nào|nào|vì sao|tại sao|phải không|"
                  r"mới nhất|kết quả|tỉ số|tỷ số|sự kiện|tin tức|tin mới|giá|thời tiết|thì sao|thế nào|ra sao)\b")
WHY = re.compile(r"\b(?:vì sao|tại sao)\b")
CAPITAL = "A-ZĐÀÁẢÃẠĂẰẮẲẴẶÂẦẤẨẪẬÈÉẺẼẸÊỀẾỂỄỆÌÍỈĨỊÒÓỎÕỌÔỒỐỔỖỘƠỜỚỞỠỢÙÚỦŨỤƯỪỨỬỮỰỲÝỶỸỴ"
NAME = re.compile(rf"(?<!\w)[{CAPITAL}][\w.&-]*(?: [{CAPITAL}][\w.&-]*)*")
CLAUSE = re.compile(r"[,;:]\s+|\s+(?:còn|trong khi|nhưng|tuy nhiên)\s+", re.I)
WORDS = {"1": "một", "2": "hai", "3": "ba", "4": "bốn", "5": "năm", "6": "sáu", "7": "bảy", "8": "tám", "9": "chín", "10": "mười"}


def is_task(question: str) -> bool:
    return TASK.search(question.lower().strip()) is not None


def must_look_up(question: str) -> bool:
    text = question.lower().strip()
    return not (is_task(text) or PERSONAL.search(text) or TALK.search(text)) and FACT.search(text) is not None


def is_concept(question: str) -> bool:
    """Something general knowledge can explain when no article does: no person, place, number or date in it."""
    text = question.strip()
    if is_task(text):
        return True
    return WHY.search(text.lower()) is not None and not re.search(rf"\d|\b(?:hôm|vừa|năm|tháng|tuần)\b|(?<=\s)[{CAPITAL}]", text)


def plain(text: str) -> str:
    """No accents, spaces or marks, so that "Thanh Niên" is found in thanhnien.vn."""
    text = unicodedata.normalize("NFD", text.lower().replace("đ", "d"))
    return re.sub(r"[\W_]+", "", "".join(c for c in text if not unicodedata.combining(c)))


def spelled(text: str) -> str:
    """English articles write "$20M" where a Vietnamese answer says "20 triệu USD"."""
    return text + " USD đô la Mỹ" * ("$" in text or "dollar" in text.lower()) + " VND" * ("đồng" in text.lower())


def numbers(text: str) -> set[str]:
    return {re.sub(r"[.,]", "", n).lstrip("0") or "0" for n in re.findall(r"\d+(?:[.,]\d+)*", text)}


def clauses(sentence: str) -> list[str]:
    return CLAUSE.split(re.sub(r"\[\d+\]|[*_`#]+", "", re.sub(r"(?m)^\s*(?:\d+[.)]|[-•])\s+", "", sentence)).strip())


def claims(clause: str) -> tuple[set[str], list[str]]:
    """The numbers and the names that a source has to contain."""
    names = []
    for match in NAME.finditer(clause):
        name = match[0].strip(".")
        if match.start() == 0:  # a capital that only begins the sentence or clause proves nothing
            name = name.partition(" ")[2]
        if len(plain(name)) > 1:
            names.append(name)
    return numbers(clause), names


QUOTE_CHARS = 420
DAY = re.compile(r"^Bài đăng ngày (\d\d/\d\d/\d{4})$", re.M)


def pieces(text: str) -> list[str]:
    """Passages short enough to show: whole paragraphs, or neighbouring sentences of a long one."""
    found = []
    for line in text.split("\n"):
        if len(line) <= QUOTE_CHARS:
            found.append(line)
            continue
        sentences = re.split(r"(?<=[.!?])\s+", line)
        for start in range(len(sentences)):
            passage = sentences[start]
            if len(passage) > QUOTE_CHARS:  # at a word: the browser finds only whole words in the page
                passage = passage[:QUOTE_CHARS].rpartition(" ")[0]
            for following in sentences[start + 1:]:
                if len(passage) + len(following) >= QUOTE_CHARS:
                    break
                passage += " " + following
            found.append(passage)
    return [f for f in found if f.strip() and not DAY.match(f)]


class Evidence:
    """The texts an answer may use. `common` (the question, today's date) may be repeated next to any of them."""

    def __init__(self, sources: list[str], common: str = ""):
        self.texts = sources
        sources = [spelled(s) for s in sources]
        self.sources = [(numbers(f"{s} {common}") | {n for n, w in WORDS.items() if re.search(rf"\b{w}\b", s.lower())}, plain(f"{s} {common}"))
                        for s in sources]

    def missing(self, sentence: str) -> list[str]:
        """What no single source says. Each clause is checked against one source at a time, so a number from
        one article cannot be credited to another."""
        problems: list[str] = []
        for clause in clauses(sentence):
            wanted, names = claims(clause)
            lacks = [[n for n in sorted(wanted) if n not in known] + [n for n in names if plain(n) not in text]
                     for known, text in self.sources]
            problems += min(lacks, key=len) if lacks else [*sorted(wanted), *names]
        return problems

    def citations(self, sentence: str) -> list[dict]:
        """Where the reader can check the sentence: [{source, quote, terms}], at most one passage per article.
        [] when no passage says it, as with "Bạn nên xem thêm": a number there would promise a proof that is not one."""
        wanted, names = set(), []
        for clause in clauses(sentence):
            some, more = claims(clause)
            wanted, names = wanted | some, names + more
        words = {w for w in re.findall(r"\w+", sentence.lower()) if len(w) > 1}
        found = []
        for index, text in enumerate(self.texts):
            header, _, body = text.partition("\n")
            day = DAY.search(body)
            # The article's date and the paper's name stand above the quote; the quote has to prove the rest.
            known = plain(f"{header.partition(']')[0]}")
            facts = wanted - (numbers(day[1]) if day else set())
            who = [n for n in names if plain(n) not in known]
            rated = []
            for passage in pieces(body):
                seen, flat, spoken = numbers(passage), plain(spelled(passage)), passage.lower()
                hits = {n for n in facts if n in seen or n in WORDS and re.search(rf"\b{WORDS[n]}\b", spoken)} | {n for n in who if plain(n) in flat}
                rated.append((len(hits), len(words & set(re.findall(r"\w+", spoken))) / (len(words) or 1), passage, hits))
            if not rated:
                continue
            _, common, quote, hits = max(rated, key=lambda r: r[:2])
            total = len({*facts, *who})
            if len(hits) < total:  # the sentence joins two places of the article: show both
                _, _, more, extra = max(rated, key=lambda r: (len(r[3] - hits), r[1]))
                if extra - hits and more not in quote and quote not in more:
                    quote, hits = f"{quote}\n{more}", hits | extra
            score = len(hits) / total if total else common
            if score >= (0.75 if total else 0.5):
                found.append((score, common, index, quote))
        found.sort(key=lambda f: (-f[0], -f[1]))
        # Others are listed too only when they say as much as the best one.
        found = [f for f in found if f[0] >= found[0][0] - 0.01][:2]
        return [{"source": index + 1, "quote": quote, "terms": marks(quote, wanted, names)} for _, _, index, quote in sorted(found, key=lambda f: f[2])]


def marks(quote: str, wanted: set[str], names: list[str]) -> list[str]:
    """The words of the quote to highlight, as they are written there."""
    figures = [n for n in re.findall(r"(?<![\w/.,])\d+(?:[.,]\d+)*(?![\w/])", quote) if numbers(n) <= wanted]
    whole = [n for n in names if n in quote and (" " in n or n.isupper())]
    return list(dict.fromkeys([*whole, *figures]))
