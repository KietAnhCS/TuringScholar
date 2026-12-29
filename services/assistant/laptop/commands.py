"""Browser commands understood without the language model, so "quay lại" answers at once.

`understand()` is all-or-nothing: unless every part of the sentence is a known command it returns None and
the model decides. That keeps questions such as "cách quay lại video" from moving the browser.
"""
from __future__ import annotations

import ast
import datetime
import operator
import re
import unicodedata
import urllib.parse

SITES = {
    "https://www.youtube.com/": "youtube|you tube|diu túp|du túp|yt",
    "https://www.google.com/": "google|gu gồ|gút gồ",
    "https://www.facebook.com/": "facebook|face book|phây búc|phây|fb",
    "https://mail.google.com/": "gmail|gờ mail|hộp thư gmail",
    "https://www.google.com/maps": "google maps|google map|bản đồ",
    "https://drive.google.com/": "google drive|drive",
    "https://translate.google.com/": "google dịch|google translate",
    "https://chat.zalo.me/": "zalo|za lô",
    "https://www.tiktok.com/": "tiktok|tik tok|tóp tóp",
    "https://www.instagram.com/": "instagram|insta",
    "https://x.com/": "twitter|trang x",
    "https://shopee.vn/": "shopee|sốp pi",
    "https://www.lazada.vn/": "lazada",
    "https://tiki.vn/": "tiki",
    "https://vi.wikipedia.org/": "wikipedia|wiki",
    "https://github.com/": "github|git hub",
    "https://stackoverflow.com/": "stack overflow|stackoverflow",
    "https://claude.ai/": "claude",
    "https://chatgpt.com/": "chatgpt|chat gpt",
    "https://www.netflix.com/": "netflix",
    "https://open.spotify.com/": "spotify",
    "https://zingmp3.vn/": "zing mp3|zingmp3|zing",
    "https://vnexpress.net/": "vnexpress|vn express|vê en ích pờ rét|vi en express",
    "https://tuoitre.vn/": "tuổi trẻ|báo tuổi trẻ",
    "https://thanhnien.vn/": "thanh niên|báo thanh niên",
    "https://dantri.com.vn/": "dân trí|báo dân trí",
    "https://vietnamnet.vn/": "vietnamnet|việt nam net",
    "https://nhandan.vn/": "nhân dân|báo nhân dân",
    "https://kenh14.vn/": "kênh 14|kênh mười bốn|kenh14",
    "https://coccoc.com/": "cốc cốc|coccoc",
}
SITE_OF = {alias: url for url, aliases in SITES.items() for alias in aliases.split("|")}

SEARCH_URL = {
    "google": "https://www.google.com/search?q={}",
    "youtube": "https://www.youtube.com/results?search_query={}",
    "maps": "https://www.google.com/maps/search/{}",
    "wikipedia": "https://vi.wikipedia.org/w/index.php?search={}",
    "shopee": "https://shopee.vn/search?keyword={}",
    "tiki": "https://tiki.vn/search?q={}",
    "github": "https://github.com/search?q={}",
}
SEARCH_NAMES = {"google": "google", "gu gồ": "google", "youtube": "youtube", "you tube": "youtube", "yt": "youtube",
                "google maps": "maps", "google map": "maps", "bản đồ": "maps", "wikipedia": "wikipedia",
                "wiki": "wikipedia", "shopee": "shopee", "tiki": "tiki", "github": "github"}
LABELS = {"google": "Google", "youtube": "YouTube", "maps": "Google Maps", "wikipedia": "Wikipedia",
          "shopee": "Shopee", "tiki": "Tiki", "github": "GitHub"}

# name -> (what the model is told, what the user is told when it is done)
CONTROLS = {
    "back": ("quay lại trang trước", "Đã quay lại trang trước."),
    "forward": ("đi tới trang sau", "Đã đi tới trang sau."),
    "home": ("về trang chủ", "Đã về trang chủ."),
    "reload": ("tải lại trang", "Đã tải lại trang."),
    "new_tab": ("mở tab mới", "Đã mở tab mới."),
    "close_tab": ("đóng tab đang mở", "Đã đóng tab."),
    "next_tab": ("sang tab kế tiếp", "Đã sang tab kế tiếp."),
    "previous_tab": ("về tab trước đó", "Đã về tab trước."),
    "scroll_down": ("cuộn xuống", "Đã cuộn xuống."),
    "scroll_up": ("cuộn lên", "Đã cuộn lên."),
    "scroll_top": ("lên đầu trang", "Đã lên đầu trang."),
    "scroll_bottom": ("xuống cuối trang", "Đã xuống cuối trang."),
    "zoom_in": ("phóng to", "Đã phóng to."),
    "zoom_out": ("thu nhỏ", "Đã thu nhỏ."),
    "zoom_reset": ("cỡ chữ bình thường", "Đã về cỡ bình thường."),
    "bookmark": ("lưu trang vào dấu trang", "Đã lưu trang này vào dấu trang."),
    "history": ("mở lịch sử duyệt web", "Đã mở lịch sử."),
    "downloads": ("mở danh sách tải xuống", "Đã mở mục tải xuống."),
    "settings": ("mở cài đặt", "Đã mở cài đặt."),
    "full_screen": ("bật hoặc tắt toàn màn hình", "Mình đã gửi lệnh đổi chế độ toàn màn hình."),
    "print": ("in trang", "Mình đã gửi lệnh in."),
    "media_play": ("phát video", "Đã phát."),
    "media_pause": ("tạm dừng video", "Đã tạm dừng."),
}

PAGE = r"(?: (?:trang|bài)(?: web| viết| báo)?)"
RULES = [(re.compile(pattern), action) for pattern, action in [
    (r"(?:quay |trở |đi )?về (?:trang chủ|màn hình chính|home)|trang chủ|(?:mở|quay lại|trở lại) trang chủ", "home"),
    (r"(?:quay|trở) (?:lại|về|ngược lại)(?: trang)?(?: trước| cũ)?(?: đó)?|lùi lại|back|về trang trước", "back"),
    (r"(?:đi |tiến )(?:tới|tiếp|lên)(?: trang sau)?|(?:sang |qua )?trang sau|forward", "forward"),
    (r"(?:tải|load) lại(?: trang)?(?: này)?|làm mới(?: trang)?(?: này)?|refresh|reload", "reload"),
    (r"(?:mở |tạo |thêm )*(?:một |1 )?(?:tab|thẻ) mới", "new_tab"),
    (r"(?:đóng|tắt) (?:tab|thẻ|trang)(?: web)?(?: này| hiện tại| đang mở)?", "close_tab"),
    (r"(?:chuyển |sang |qua )*(?:tab|thẻ) (?:tiếp theo|kế tiếp|kế bên|bên cạnh|sau)", "next_tab"),
    (r"(?:chuyển |sang |qua |về |quay lại )*(?:tab|thẻ) (?:trước|trước đó|cũ)", "previous_tab"),
    (r"(?:cuộn |kéo |lướt )?(?:xuống|về) (?:cuối|dưới cùng|cuối cùng)(?: trang)?", "scroll_bottom"),
    (r"(?:cuộn |kéo |lướt )?(?:lên|về) (?:đầu|trên cùng)(?: trang)?", "scroll_top"),
    (r"(?:cuộn|kéo|lướt)(?: trang)?(?: xuống)?(?: dưới)?(?: nữa| tiếp| thêm)?|xuống (?:dưới|nữa|tiếp)", "scroll_down"),
    (r"(?:cuộn|kéo|lướt)(?: trang)? lên(?: trên)?(?: nữa| tiếp| thêm)?|lên trên", "scroll_up"),
    (r"chữ (?:này |ở đây )?(?:nhỏ|bé) quá\b.*", "zoom_in"),
    (r"chữ (?:này |ở đây )?(?:to|lớn) quá\b.*", "zoom_out"),
    (r"phóng to(?: trang| chữ)?(?: này)?(?: lên)?(?: nữa)?|(?:cho )?chữ to (?:lên|hơn)", "zoom_in"),
    (r"thu nhỏ(?: trang| chữ)?(?: này)?(?: lại)?(?: nữa)?|(?:cho )?chữ nhỏ (?:lại|hơn)", "zoom_out"),
    (r"(?:cỡ|kích thước)(?: chữ)? (?:bình thường|mặc định)", "zoom_reset"),
    (r"(?:lưu|đánh dấu|bookmark)(?: lại)?" + PAGE + r"(?: này)?(?: lại)?(?: vào dấu trang)?", "bookmark"),
    (r"(?:mở|xem|cho xem)(?: mục| trang)? (?:lịch sử|nhật ký)(?: duyệt web| web| truy cập)?", "history"),
    (r"(?:mở|xem)(?: mục| danh sách)? (?:tải xuống|tải về|download|downloads|file đã tải|tệp đã tải)", "downloads"),
    (r"(?:mở|vào)(?: mục| phần)? (?:cài đặt|thiết lập)", "settings"),
    (r"(?:bật |mở |thoát |tắt )?(?:chế độ )?toàn màn hình", "full_screen"),
    (r"in" + PAGE + " này", "print"),
    (r"(?:tạm dừng|dừng|ngừng|tắt)(?: phát)? (?:video|nhạc|clip)(?: này| lại)?|tạm dừng", "media_pause"),
    (r"(?:phát|bật|chạy|tiếp tục(?: phát)?) (?:video|clip|nhạc)(?: này| tiếp| lên)?|phát(?: tiếp| lên)?", "media_play"),
]]

POLITE = (r"bạn ơi|trợ lý ơi|ê|này|hãy|làm ơn|vui lòng|bạn|(?:hãy )?giúp (?:mình|tôi|tao|em|anh|chị|t)|"
          r"cho (?:mình|tôi|tao|em|anh|chị|t)|(?:mình|tôi|tao|em|anh|chị|t) (?:muốn|cần)|bây giờ|rồi")
TAIL = r"đi|nhé|nha|với|dùm|giùm|giúp|ạ|luôn|nào|cái|hộ|coi|xem nào|(?:giúp|giùm|dùm|hộ|cho) (?:mình|tôi|tao|em|anh|chị|t)|được không|liền|xem"
OPEN = r"(?:mở|vào|truy cập|đi đến|đi tới|ghé|sang|qua|lên|bật|xem|đọc)(?: giúp| cho (?:mình|tôi|em|anh|chị|t))?(?: trang web| trang| web| website| ứng dụng| app)?"
DOMAIN = re.compile(r"(?:https?://)?((?:[a-z0-9-]+\.)+[a-z]{2,})(/\S*)?")
UNITS = {"không": 0, "một": 1, "mốt": 1, "hai": 2, "ba": 3, "bốn": 4, "tư": 4, "năm": 5, "lăm": 5, "sáu": 6, "bảy": 7,
         "bẩy": 7, "tám": 8, "chín": 9}
NUMBER = r"\d+|(?:(?:" + "|".join([*UNITS, "mười", "mươi", "rưỡi"]) + r") ?)+"


def tidy(text: str) -> str:
    text = unicodedata.normalize("NFC", text).lower()
    text = re.sub(r"[!?;“”\"]|[.,:](?=\s|$)", " ", text)
    return " ".join(text.split())


def bare(text: str) -> str:
    """Drop "bạn ơi … giúp mình nhé" and "tao kêu … mà" around a command; southern "vô" is "vào"."""
    text = re.sub(r"^(?:(?:tao|tôi|mình|tui|t|em) (?:kêu|bảo|nói)(?: là)?|sao (?:mày |bạn )?(?:không|chưa)|cho (?:tui|tớ)) (?=(?:vào|vô|dô|zô|mở)\b)", "", text)
    text = re.sub(rf"^và (?={KIND}\b)", "vào ", text)  # misheard "vào trang ..."
    text = re.sub(r"\b(?:vô|dô|zô)(?= )", "vào", re.sub(r"(?: cơ)? mà$", "", text), count=1)
    while True:
        shorter = re.sub(rf"^(?:{POLITE})\s+|\s+(?:{TAIL})$", "", text).strip()
        if shorter == text:
            return text
        text = shorter


def number(text: str) -> int | None:
    text = text.strip()
    if text.isdigit():
        return int(text)
    if text in ("đầu", "đầu tiên", "nhất"):
        return 1
    if text == "nhì":
        return 2
    total, seen = 0, False
    for word in text.split():
        if word == "mười":
            total, seen = total + 10, True
        elif word == "mươi" and seen:
            total *= 10
        elif word in UNITS:
            total, seen = total + UNITS[word], True
        else:
            return None
    return total if seen else None


def site_url(name: str) -> str | None:
    """A known site, or an address the user said. Never a guess: a wrong guess could be somebody's fake site."""
    name = re.sub(r"^(?:trang web|trang|web|website|app|ứng dụng) ", "", tidy(name))
    name = re.sub(r"^(?:mạng xã hội|mua sắm|mua hàng|bán hàng|xem phim|xem video|nghe nhạc|báo|tin tức|tìm kiếm) (?=.)", lambda m: "" if name[m.end():] in SITE_OF else m[0], name)
    if name in SITE_OF:
        return SITE_OF[name]
    spelled = re.sub(r"\s*(?:\.| chấm )\s*", ".", name)
    match = DOMAIN.fullmatch(spelled)
    return f"https://{match.group(1)}{match.group(2) or ''}" if match else None


def search_url(site: str, query: str) -> str:
    return SEARCH_URL[site].format(urllib.parse.quote_plus(query))


def control(name: str) -> dict:
    return {"name": name, "args": {}, "say": CONTROLS[name][1]}


def open_site(url: str, new_tab: bool = False) -> dict:
    host = urllib.parse.urlsplit(url).hostname.removeprefix("www.")
    return {"name": "open_url", "args": {"url": url, "new_tab": new_tab}, "say": f"Đã mở {host}."}


def search_on(site: str, query: str) -> dict:
    return {"name": "open_url", "args": {"url": search_url(site, query), "new_tab": False},
            "say": f"Đã tìm “{query}” trên {LABELS[site]}."}


def open_result(n: int) -> dict:
    return {"name": "open_result", "args": {"number": n}, "say": f"Đã mở kết quả số {n}."}


LAST = -1  # "cái cuối": the app or refs.py knows how long the list is


def open_named(which: str = "that") -> dict:
    """The page just talked about ("that") or another one ("other"); refs.py finds its address."""
    return {"name": "open_named", "args": {"which": which}, "say": ""}


def open_link(text: str) -> dict:
    return {"name": "open_link", "args": {"text": text}, "say": "Đã mở liên kết."}


def read_page(question: str) -> dict:
    return {"name": "read_page", "args": {"question": question}, "say": ""}


def timer(seconds: int, label: str) -> dict:
    hours, rest = divmod(seconds, 3600)
    minutes, secs = divmod(rest, 60)
    when = " ".join(f"{n} {unit}" for n, unit in ((hours, "giờ"), (minutes, "phút"), (secs, "giây")) if n)
    say = f"Mình sẽ nhắc bạn sau {when}" + (f": {label}." if label else ".")
    return {"name": "timer", "args": {"seconds": seconds, "label": label}, "say": say + " Nhớ để ứng dụng mở nhé."}


def tell(text: str) -> dict:
    return {"name": "tell", "args": {}, "say": text}


_OPS = {ast.Add: operator.add, ast.Sub: operator.sub, ast.Mult: operator.mul, ast.Div: operator.truediv,
        ast.USub: operator.neg, ast.UAdd: operator.pos}


def calculate(expression: str) -> str | None:
    """+ - x / and brackets, exactly; None when it is anything else."""
    text = re.sub(r"(?<=\d)\s*(?:x|×|nhân(?: với)?)\s*(?=[\d(])", "*", tidy(expression))
    text = re.sub(r"\s*(?:÷|chia(?: cho)?)\s*", "/", text)
    text = re.sub(r"\s*cộng(?: với)?\s*", "+", text)
    text = re.sub(r"\s*trừ(?: đi)?\s*", "-", text)
    text = re.sub(r"(?<=\d)\.(?=\d{3}(?!\d))", "", text).replace(",", ".")
    if len(text) > 80 or not re.fullmatch(r"[\d\s.+\-*/()]+", text) or "**" in text or "//" in text:
        return None

    def value(node):
        if isinstance(node, ast.Constant) and isinstance(node.value, (int, float)):
            return node.value
        if isinstance(node, ast.BinOp) and type(node.op) in _OPS:
            return _OPS[type(node.op)](value(node.left), value(node.right))
        if isinstance(node, ast.UnaryOp) and type(node.op) in _OPS:
            return _OPS[type(node.op)](value(node.operand))
        raise ValueError

    try:
        tree = ast.parse(text.strip(), mode="eval").body
        if not isinstance(tree, (ast.BinOp, ast.UnaryOp)):
            return None
        result = round(value(tree), 6)
    except (ValueError, SyntaxError, ZeroDivisionError, OverflowError):
        return None
    shown = f"{result:,.6f}".rstrip("0").rstrip(".")
    return shown.replace(",", " ").replace(".", ",").replace(" ", ".")


def _timer(text: str) -> dict | None:
    match = re.fullmatch(
        rf"(?:(?:đặt )?hẹn giờ|đặt giờ|đếm ngược|nhắc|báo thức|nhắc nhở)(?: (?:mình|tôi|tao|em|anh|chị|t))?(?P<before> .+?)??"
        rf"(?: sau| trong)? (?P<n>{NUMBER}) ?(?P<unit>giây|phút|tiếng|giờ)(?P<half> rưỡi)?(?: nữa)?(?: (?:thì )?(?:nhắc )?(?P<after>.+))?",
        text)
    if not match:
        return None
    n = number(match["n"])
    unit = {"giây": 1, "phút": 60}.get(match["unit"], 3600)
    # "nhắc họp lúc 3 giờ chiều" is a time of day, not a countdown.
    if not n or "lúc" in text.split() or (match["unit"] == "giờ" and not re.search(r"sau|nữa|hẹn|đếm|trong", text)):
        return None
    label = " ".join(x.strip() for x in (match["before"], match["after"]) if x)
    label = re.sub(r"^(?:mình|tôi|em|anh|chị|t|là)\s+|\s+sau$", "", label).strip()
    seconds = n * unit + (unit // 2 if match["half"] else 0)
    return timer(seconds, label) if seconds <= 24 * 3600 else None


FASTER = {"một phẩy hai lăm": 1.25, "một phẩy hai mươi lăm": 1.25, "1,25": 1.25, "1.25": 1.25, "một phẩy năm": 1.5, "rưỡi": 1.5, "1,5": 1.5, "1.5": 1.5,
          "đôi": 2, "hai": 2, "2": 2}


def speed(text: str) -> dict | None:
    """"phát nhanh lên gấp hai lần" -> twice as fast; only the speeds that the app knows."""
    if re.fullmatch(r"(?:cho )?(?:phát|chạy|xem|video|tốc độ)(?: video| chạy| phát)?(?: về)?(?: tốc độ)? bình thường(?: lại)?", text):
        rate = 1
    elif re.fullmatch(r"(?:cho )?(?:phát|chạy|video|tua)(?: video| chạy| phát)? chậm(?: lại| hơn)?", text):
        rate = 0.75
    elif match := re.fullmatch(rf"(?:cho |tăng )?(?:phát|chạy|video|tua|xem|tốc độ)(?: video| chạy| phát| tốc độ)?(?: nhanh)?(?: lên| hơn)?(?: tốc độ)?"
                               rf"(?: (?:gấp |x ?)?(?P<by>{'|'.join(map(re.escape, sorted(FASTER, key=len, reverse=True)))})(?: lần| x)?)?", text):
        if not match["by"] and not re.search(r"nhanh|tăng", text):
            return None
        rate = FASTER.get(match["by"], 1.5)
    else:
        return None
    return {"name": "media_speed", "args": {"rate": rate}, "say": "Đã về tốc độ bình thường." if rate == 1 else f"Đã đổi tốc độ phát thành {str(rate).replace('.', ',')} lần."}


def open_video(n: int) -> dict:
    """The n-th video in the list on screen (YouTube)."""
    return {"name": "open_video", "args": {"number": n}, "say": ""}


def takes_words(action: dict) -> bool:
    """Is what was said passed on as words to look for? Then a misheard word matters."""
    return action["name"] == "open_link" or action["name"] == "open_url" and re.search(r"[?&/](?:search|q|query|search_query|keyword)\b", action["args"]["url"]) is not None


def and_play(actions: list[dict], spoken: str) -> list[dict]:
    """"mở youtube tìm bài ... phát giúp tôi luôn" is done when the song plays, not when its search page is there."""
    on_youtube = len(actions) == 1 and actions[0]["name"] == "open_url" and actions[0]["args"]["url"].startswith(SEARCH_URL["youtube"].format(""))
    return [*actions, open_video(1)] if on_youtube and re.search(r"\b(?:phát|bật|nghe)\b", tidy(spoken)) else actions


def _one(text: str, original: str, after_open: bool, now: datetime.datetime) -> dict | None:
    for pattern, name in RULES:
        if pattern.fullmatch(text):
            return control(name)
    if command := speed(text):
        return command
    if re.fullmatch(r"(?:xóa|xoá|dọn)(?: hết| toàn bộ)? lịch sử(?: duyệt web| web| truy cập| tìm kiếm)?", text):
        return {**control("history"), "say": "Đã mở lịch sử. Mình không tự xoá được, bạn bấm xoá ở trang này nhé."}
    match = re.fullmatch(rf"(?:(?:mở|vào|xem|phát|bật|bấm vào|bấm|chọn) )?(?:cái )?(?:video|clip)(?: (?:số |thứ )?(?P<n>đầu tiên|đầu|nhất|nhì|{NUMBER}))?(?: đó| ấy)?(?: á| ấy)?", text)
    if match and (match["n"] or re.match(r"(?:mở|vào|xem|bấm|chọn)", text)) and (n := number(match["n"] or "đầu")):
        return open_video(n)
    # Without a place to look, a song is on YouTube and not in the news.
    if (match := re.fullmatch(r"(?:phát|bật|nghe)(?: cho (?:tôi|mình|em|anh))? (?:bài hát|ca khúc|bài|nhạc) (?P<q>.+)", text)) and not re.search(r"\b(?:trên|ở|báo|viết|này|đó)\b", text):
        return search_on("youtube", match["q"])

    names = "|".join(sorted(SEARCH_NAMES, key=len, reverse=True))
    match = (re.fullmatch(rf"(?:tìm kiếm|tìm|tra cứu|tra|mở|bật|phát|nghe|xem) (?P<q>.+?) (?:trên|ở|bằng|trong) (?P<s>{names})", text)
             or re.fullmatch(rf"(?:{OPEN} )?(?P<s>{names}) (?:tìm kiếm|tìm|mở bài|mở|phát|bật) (?P<q>.+)", text)
             or re.fullmatch(rf"(?:tìm kiếm|tìm|tra) (?P<s>{names}) (?P<q>.+)", text))
    if match:
        return search_on(SEARCH_NAMES[match["s"]], match["q"])

    match = re.fullmatch(rf"(?:mở|vào|xem|bấm vào|bấm|chọn) (?:kết quả|link|liên kết|đường link|trang|bài|cái|tin|mục)"
                         rf"(?: số| thứ)? (?P<n>đầu tiên|đầu|nhất|nhì|{NUMBER})", text)
    if match and (n := number(match["n"])):
        return open_result(n)
    if re.fullmatch(rf"(?:(?:mở|vào|xem|bấm vào|bấm|chọn) )?(?:kết quả|link|trang|bài|cái|tin|mục) (?:cuối cùng|cuối|chót)", text):
        return open_result(LAST)
    if JUST_NAMED.fullmatch(text) or text in ("vào", "mở", "mở ra", "vào xem", "mở lên") or re.fullmatch(rf"(?:mở|vào|xem) {KIND}", text):
        return open_named()
    if ANOTHER.fullmatch(text):
        return open_named("other")
    match = re.fullmatch(r"(?:bấm|nhấn|ấn|click|nhấp)(?: vào)?(?: (?:bài|tin|link|liên kết|đường link|mục))?(?: viết| báo)?"
                         r"(?: (?:nói |viết )?về| có chữ| tên)? (?P<text>.+)", text)
    if match and not re.match(r"(?:ấn (?:độ|tượng|phẩm|bản|định)|nhấn mạnh|bấm huyệt)\b", text):
        return open_link(match["text"])
    match = re.fullmatch(rf"(?:chuyển |sang |qua |mở )*(?:tab|thẻ)(?: số| thứ)? (?P<n>đầu tiên|đầu|{NUMBER})", text)
    if match and (n := number(match["n"])):
        return {"name": "switch_tab", "args": {"number": n}, "say": f"Đã sang tab {n}."}

    match = re.fullmatch(r"(?:mở|nghe|bật|phát|xem) (?:nhạc|phim|video|tin|tin tức) (?:trên|ở) (?P<site>.+)", text)
    if match and (url := site_url(match["site"])):
        return open_site(url)
    match = re.fullmatch(rf"{OPEN} (?P<site>.+?)(?P<new> (?:trong|ở|bằng|sang) (?:tab|thẻ) mới)?", text)
    if match and (url := site_url(match["site"])):
        return open_site(url, bool(match["new"]))
    match = re.fullmatch(r"(?:mở )?(?:tab|thẻ) mới (?:vào |mở )?(?P<site>.+)", text)
    if match and (url := site_url(match["site"])):
        return open_site(url, True)

    about_page = re.fullmatch(rf"(?:tóm tắt|đọc(?: to)?|dịch|giải thích|phân tích)\b.*{PAGE}(?: này| đó| đang mở| hiện tại)?\b.*", text)
    if about_page and re.search(r"này|đó|đang mở|hiện tại", text):
        return read_page(original)
    if after_open and re.match(r"(?:tóm tắt|đọc|xem có|cho biết|dịch)\b", text):
        return read_page(original)
    if re.fullmatch(r"tóm tắt(?: lại)?|trang(?: web)? này (?:nói|viết) (?:về )?(?:cái )?gì|bài này (?:nói|viết) (?:về )?(?:cái )?gì", text):
        return read_page(original)

    if re.fullmatch(r"(?:là |giờ là )?mấy giờ(?: rồi)?|giờ là mấy giờ(?: rồi)?|xem giờ", text):
        return tell(f"Bây giờ là {now:%H} giờ {now:%M} phút.")
    if re.fullmatch(r"hôm nay(?: là)? (?:thứ mấy|ngày mấy|ngày bao nhiêu|ngày gì|thứ mấy ngày mấy|mùng mấy)", text):
        day = ["thứ Hai", "thứ Ba", "thứ Tư", "thứ Năm", "thứ Sáu", "thứ Bảy", "Chủ nhật"][now.weekday()]
        return tell(f"Hôm nay là {day}, ngày {now.day} tháng {now.month} năm {now.year}.")

    expression = re.sub(r"^tính |\s*(?:=|bằng (?:mấy|bao nhiêu)|là (?:mấy|bao nhiêu))\s*$", "", text)
    if result := calculate(expression):
        return tell(f"Kết quả là {result}.")
    return _timer(text)


# An order to go somewhere, when the place is a topic ("vào trang web giá vàng hôm nay") and not a known site.
WHO = r"(?:mình|tôi|tao|tui|tớ|em|anh|chị|con|t)"
ORDER = rf"(?:đi )?(?:{{}})(?: hẳn| thẳng| luôn| lại| lẹ)?(?: (?:giúp|giùm|dùm|hộ|cho)(?: {WHO})?)?(?: vào)?(?: hẳn| thẳng| luôn)?(?: xem| coi)?(?: cái)?"
KIND = r"(?:trang web|website|web|trang báo|trang tin|trang(?! (?:trại|phục|sức|điểm|bị|thiết bị|trí)\b)|bài báo|bài viết|bài(?! (?:gián tiếp|trực tiếp|hát|văn|thơ|tập|lô|học|thi)\b)|link)"
ABOUT = r"(?: (?:có )?liên quan (?:tới|đến|về)| (?:nói |viết )?về| có)?"
GO_TO = [re.compile(ORDER.format(rf"mở|vào|truy cập|đi đến|đi tới|ghé|sang|qua|lên|(?:đưa|dẫn) {WHO} (?:tới|đến|vào|sang|qua)") + rf" (?P<kind>{KIND}){ABOUT} (?P<topic>.+)"),
         re.compile(ORDER.format("mở|vào|truy cập|ghé") + r" (?P<topic>(?:tin(?! nhắn)|báo(?! cáo)|giá(?! trị)|thời tiết|kết quả|lịch thi đấu|tỉ giá|tỷ giá)\b.+)")]
NOT_A_TOPIC = re.compile(r"^(?:này|trên|đó|đấy|ấy|nó|kia|khác|trước|sau|chủ|mới)\b|\bcủa (?:mình|tôi|tao|tui|em|anh|chị|t)\b|"
                         r"\b(?:rồi|sau đó|bấm)\b|\bvà (?:tóm tắt|đọc|dịch|cuộn|tìm|xem|vào|mở)\b")
ASKING = re.compile(r"\b(?:nào|gì|sao|không|bao nhiêu|bao lâu|bao tiền|bao giờ|mấy|đâu|ai)\b")
JUST_NAMED = re.compile(ORDER.format("mở|vào|xem") + rf"(?: {KIND})?(?: (?:mà )?(?:bạn|mày|em) (?:đang|vừa|mới)(?: mới)? (?:nói|nhắc|đọc|kể)(?: tới| đến| về)?"
                        r"(?: đó| đấy| ấy)?| nó| đó| đấy| ấy)(?: lên| ra)?")
ANOTHER = re.compile(rf"(?:không phải (?:cái|bài|trang|link)? ?(?:đó|này|đấy|ấy)(?: mà)?(?: là)? ?)?(?:{ORDER.format('mở|vào|xem|qua|sang')} ?)?(?:{KIND}|cái|bài|trang) (?:khác|kia|kế tiếp|tiếp theo)")
# An order beyond doubt: it may end in an action, a question back or a refusal, never in an answer or a list.
NOT_NOW = re.compile(r"^(?:đừng|khoan|cách|làm sao|làm thế nào|vì sao|tại sao|khi|nếu|hôm qua|lúc nãy)\b|\b(?:là gì|nghĩa là|bằng cách nào)\b")
CLEAR_ORDER = re.compile("|".join([
    ORDER.format("mở|vào|truy cập|ghé|qua|sang") + rf" (?:{KIND}|(?:{'|'.join(sorted(map(re.escape, SITE_OF), key=len, reverse=True))})\b).*",
    r"(?:đóng|tắt|mở|chuyển|sang|qua|về|thêm|tạo)(?: (?:cái|giùm|giúp|hộ|một|hết|các))* (?:tab|thẻ)\b.*",
    r"(?:cuộn|kéo|lướt) (?:trang|xuống|lên|tới|đến|về)\b.*",
    r"(?:phóng to|thu nhỏ|tải lại|làm mới|bookmark)\b.*",
    r"(?:quay|trở|lùi) (?:lại|về) (?:trang|chỗ|tab)\b.*",
    r"(?:bấm|nhấn|ấn|click|nhấp) (?:vào|nút|link|liên kết)\b.*",
]))
FILLER = {"ảnh", "hình", "của", "có", "tổng", "thống", "tin", "tức", "báo", "mới", "nhất", "ngày", "hôm", "nay"}


def page_about(spoken: str) -> tuple[str, bool] | None:
    """"vào trang web giá vàng hôm nay" -> ("giá vàng hôm nay", True); None when it is not an order to open a topic.

    The flag: any kind of site may be meant, not only an article. Call it after understand(), which knows the sites."""
    text = bare(tidy(spoken))
    # Politeness may hide a question word ("... năm nào"), so the uncut sentence is checked as well.
    whole = re.sub(r" (?:được không|xem nào|đi nào)$|^sao (?:mày |bạn )?(?:không|chưa) ", " ", tidy(spoken))
    for pattern in GO_TO:
        if match := pattern.fullmatch(text):
            topic, kind = match["topic"], match.groupdict().get("kind")
            if NOT_A_TOPIC.search(topic) or ASKING.search(whole) or not kind and re.match(rf"(?:{'|'.join(map(re.escape, SITE_OF))})\b", topic):
                return None
            return topic, kind in (None, "trang web", "website", "web", "trang")
    return None


def matching_pages(topic: str, results: list[dict]) -> list[dict]:
    """The results whose title has every word of the topic; words such as "tin tức hôm nay" may be missing."""
    words = set(tidy(topic).split())
    pages: list[dict] = []
    for needed in (words, words - FILLER):
        for r in results if needed else ():
            if r not in pages and needed <= set(re.findall(r"\w+", tidy(r["title"]))):
                pages.append(r)
    return pages


# "highlight" as people say it and as the speech models write it: "higline", "hiline", "hai lai".
MARK = r"(?:heli|hê l[êi]|h(?:i|igh|ight|ig|ai) ?l(?:ights?|ight?|ine?|ai|ai ?t|y)|tô (?:sáng|đậm|vàng|màu|đỏ)|bôi (?:đen|vàng|đậm|màu)|đánh dấu(?= (?:đúng |ngay |cái )*(?:chỗ|đoạn|câu|dòng)))"
THAT = r"(?:đó|đấy|ấy|vừa (?:nói|nêu|trích|rồi)|nguồn)"
TO_SOURCE = (rf"(?:mở|vào|truy cập|đi tới|đi đến|ghé|qua|sang|dẫn {WHO} (?:tới|đến|vào))(?: (?:đúng|thẳng|ngay|lại|luôn|cái|hẳn|giúp {WHO}|cho {WHO}))*"
             rf" (?:{KIND}|nguồn)")
SHOW = re.compile(rf"(?:\b(?:rồi|và|xong|sau đó|hãy|thì) )*\b(?:{TO_SOURCE} {THAT}\b|{TO_SOURCE}(?=.*\b{MARK}\b)|{MARK}\b)")
# "highlight trận MU" is a video, "highlight là gì" a question.
NOT_A_MARK = re.compile(rf"\b{MARK} (?:là gì|trận|bóng|bàn thắng|video|clip|vòng|giải|của trận)|\b(?:video|clip|cách|đừng|khoan) (?:\w+ )?{MARK}\b")
NOT_ABOUT = re.compile(rf"\b(?:{MARK}|{KIND}|{THAT}|{WHO}|mở|vào|truy cập|ghé|qua|sang|dẫn|cho|giúp|giùm|dùm|hộ|xem|coi|chỉ|chỗ|đoạn|câu|dòng|phần|nào|đúng|ngay|thẳng|luôn|lại|"
                       r"đi|nhé|nha|với|và|rồi|xong|thì|hãy|cái|có|là|ở|trong|trên|này|mà|á|à|hả|ạ|nói|mày|bạn|không|hiểu|phải|sai|bảo|ý|được|nguồn|lên|ra|vô)\b")
UPSET = re.compile(rf"\b(?:không hiểu|hiểu sai|hiểu lầm|sai rồi|nhầm|không phải|chưa đúng|{WHO} (?:nói|bảo|kêu)|ý {WHO})\b")


def about_quote(spoken: str) -> str | None:
    """"dịch phần highlight đó sang tiếng Anh" -> what to do with the passage last quoted."""
    text = tidy(spoken)
    if re.match(rf"(?:{POLITE}|\s)*(?:dịch|giải thích|tóm tắt|đọc)\b", text) and re.search(rf"\b(?:{MARK}|(?:phần|đoạn|chỗ|câu) (?:đó|đấy|ấy|vừa))\b", text):
        return re.sub(rf"(?: (?:cái|phần|đoạn|chỗ))* {MARK}\b(?: (?:đó|đấy|ấy))?", " đoạn trên", text)
    return None


def show_source(spoken: str) -> tuple[str, str] | None:
    """Wants to see where in the article the last answer comes from -> (question asked in the same breath, what to mark).

    "giá vàng bao nhiêu, vào đúng trang đó highlight giúp tôi" -> ("giá vàng bao nhiêu", "")."""
    text = tidy(spoken)
    if NOT_A_MARK.search(text) or not (match := SHOW.search(text)):
        return None
    before, rest = text[:match.start()].strip(), text[match.start():]
    # What is left of "cho tôi biết giá vàng hôm nay và vào đúng trang đó ..." without the small words is a question.
    content = NOT_ABOUT.sub(" ", re.sub(r"\b(?:biết|hỏi|muốn|cần)\b", " ", before)).split()
    joined = re.match(rf"(?:rồi|và|xong|sau đó|hãy|thì)\b|{TO_SOURCE}", rest)
    if len(content) >= 2 and (joined or ASKING.search(before) or before.startswith("tìm ")) and not re.search(r"\b(?:chỗ|đoạn|câu|dòng)\b", before):
        return re.sub(rf"(?: (?:rồi|và|xong|sau đó|thì)(?: \w+)? {KIND} {THAT})? ?(?:rồi|và|xong|sau đó|thì)?$", "", before), ""
    if not re.search(rf"\b{MARK}\b", rest) and not re.search(r"\b(?:chỗ|đoạn|câu|dòng)\b", rest):
        return None  # only "vào trang đó": understand() opens it
    return "", " ".join(NOT_ABOUT.sub(" ", f"{before} {rest}").split())


def same_wish(spoken: str, earlier: list[str]) -> str | None:
    """A complaint right after asking for the source means: do that again, properly. -> what to mark"""
    if not UPSET.search(tidy(spoken)):
        return None
    for text in reversed(earlier[-3:]):
        if show_source(text):
            return " ".join(NOT_ABOUT.sub(" ", tidy(spoken)).split())
        if not UPSET.search(tidy(text)):
            return None
    return None


def mark_source(about: str) -> dict:
    """The app knows the quotes of its answers, so it finds the page and the place."""
    return {"name": "show_source", "args": {"about": about}, "say": ""}


def is_order(spoken: str) -> bool:
    """Certainly an order to the browser, although it may not be clear which one."""
    text = bare(tidy(spoken))
    return bool(CLEAR_ORDER.fullmatch(text)) and not NOT_NOW.search(tidy(spoken)) and not ASKING.search(tidy(spoken))


def parts(spoken: str) -> list[str]:
    return [p for p in re.split(r"\s+(?:rồi|và|sau đó|xong)\s+(?:sau đó\s+|thì\s+)?", tidy(spoken)) if p]


def understand(spoken: str, now: datetime.datetime | None = None) -> list[dict] | None:
    """The commands in one sentence, in order, or None when any part needs the language model."""
    now = now or datetime.datetime.now()
    text = bare(tidy(spoken))
    if not text or len(text) > 160:
        return None
    if whole := _one(text, spoken.strip(), False, now):
        return and_play([whole], text)
    actions: list[dict] = []
    for part in parts(text):
        opened = bool(actions) and actions[-1]["name"] in ("open_url", "open_result", "open_named")
        site = next((SEARCH_NAMES[a] for a in SEARCH_NAMES if opened and actions[-1]["args"].get("url") == SITE_OF.get(a)), None)
        find = re.fullmatch(r"(?:tìm kiếm|tìm|mở bài|(?:phát|bật|nghe)(?! (?:video|clip|nhạc)$)) (.+)", bare(part))
        if site and find:
            actions[-1:] = and_play([search_on(site, find.group(1))], part)
            continue
        action = _one(bare(part), part, opened, now)
        if not action:
            return None
        actions.append(action)
    # Reading ends the turn: the page's text has to come back from the browser first.
    if any(a["name"] == "read_page" for a in actions[:-1]):
        return None
    return actions
