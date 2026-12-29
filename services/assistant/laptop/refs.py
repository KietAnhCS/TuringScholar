"""What "bài đó", "cái thứ hai", "cái khác" point to, turned into an address before anything is opened.

The app sends `state`: `named` (articles just talked about, newest first), `list` (the last search, may be empty)
and `opened` (addresses already opened) and `cited` (articles quoted in the last answer). Without it, as from the scorer, the commands pass through unchanged."""
from __future__ import annotations

import re
import urllib.parse

import commands as C

OPENS = {"open_url", "open_result", "open_link", "open_named"}


def host(url: str) -> str:
    return (urllib.parse.urlsplit(url).hostname or "").removeprefix("www.")


def pages(state: dict, key: str) -> list[dict]:
    found = [p for p in state.get(key) or [] if isinstance(p, dict) and str(p.get("url", "")).startswith(("http://", "https://"))]
    return [{"title": str(p.get("title") or host(p["url"]))[:200], "url": p["url"]} for p in found]


def open_page(page: dict) -> dict:
    return {**C.open_site(page["url"]), "say": f"Đã mở bài “{page['title']}” trên {host(page['url'])}."}


def find(action: dict, state: dict) -> dict | str:
    """The page meant, or what to tell the user."""
    named, listed = pages(state, "named"), pages(state, "list")
    if action["name"] == "open_result":
        n = action["args"]["number"] if action["args"]["number"] != C.LAST else len(listed)
        if 0 < n <= len(listed):
            return listed[n - 1]
        return f"Lần tìm gần nhất chỉ có {len(listed)} kết quả." if listed else "Chưa có danh sách kết quả nào để mở."
    if action["args"]["which"] == "other":
        opened = set(state.get("opened") or [])
        # The one just talked about is the one being turned down, opened or not.
        turned_down = {p["url"] for p in named[:1]}
        page = next((p for p in named + listed if p["url"] not in opened | turned_down), None)
        return page or "Mình không còn bài nào khác trong danh sách. Bạn muốn tìm chủ đề nào?"
    return (named or listed or ["Bạn muốn mở bài nào?"])[0]


def article_meant(actions: list[dict], spoken: str, state: dict | None) -> list[dict]:
    """"vào trang web đó" after an answer from vov.vn is that article; the model tends to open the front page."""
    if actions and actions[0]["name"] == "open_url" and re.search(rf"\b{C.KIND} {C.THAT}\b", C.tidy(spoken)):
        url = actions[0]["args"]["url"]
        if urllib.parse.urlsplit(url).path in ("", "/"):
            for page in pages(state or {}, "cited") + pages(state or {}, "named"):
                if host(page["url"]) == host(url):
                    return [open_page(page), *actions[1:]]
    return actions


def settle(actions: list[dict], state: dict | None, tab: dict | None = None) -> list[dict]:
    """The same commands with real addresses. One that cannot be carried out becomes a sentence and ends the list."""
    done: list[dict] = []
    watching = str((tab or {}).get("url", "")).startswith("https://www.youtube.com/results")
    for action in actions:
        if action["name"] == "open_result" and watching and action["args"]["number"] != C.LAST:
            action = C.open_video(action["args"]["number"])  # "cái thứ hai" while looking at a list of videos
        if action["name"] == "open_result" and done and done[-1]["name"] in OPENS:
            # "mở Tuổi Trẻ rồi bấm bài đầu tiên": the number counts on that page, not in our last search.
            return done + [C.tell("Mình chưa chọn được bài theo số thứ tự trên trang web, bạn nói tên bài nhé.")]
        if action["name"] == "open_named" or action["name"] == "open_result" and state is not None:
            page = find(action, state or {})
            if isinstance(page, str):
                return done + [C.tell(page)]
            action = open_page(page)
        done.append(action)
    return done
