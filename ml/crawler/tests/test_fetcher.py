import asyncio

import pytest

from ml.crawler.fetcher import ATTEMPTS, Fetcher, is_shell, is_wall
from ml.crawler.model import Page
from ml.crawler.polite import Politeness
from ml.crawler.settings import Settings

URL = "https://a.vn/bai-viet"
ARTICLE = "<html><head><title>Bài</title><script>x</script></head><body><p>" + "Hôm nay trời nắng đẹp. " * 60 + "</p></body></html>"
SHELL = '<html><head><title>App</title></head><body><noscript>Hãy bật JavaScript</noscript><div id="root"></div><script src="/a.js"></script></body></html>'
WALLS = [
    "<html><title>x</title><body>Checking your browser before accessing a.vn<script></script></body></html>",
    "<html><body><script src='/cdn-cgi/challenge-platform/h/b/orchestrate/jsch/v1'></script></body></html>",
    "<html><body><p>Vui lòng xác nhận bạn không phải là robot</p></body></html>",
    '<html><body><script>document.cookie="D1N=abc"+"; path=/";window.location.reload(true);</script></body></html>',
]


class FakeEngine:
    def __init__(self, *answers, hops=()):
        self.answers, self.hops, self.calls, self.guard = list(answers), hops, [], None

    async def fetch(self, url, mode="http", etag="", last_modified=""):
        self.calls.append((mode, etag))
        for hop in (url, *self.hops):
            if reason := await self.guard(hop):
                return Page(url, hop, 301 if hop != url else 0, error=reason, mode=mode)
        status, html, error, *after = self.answers[min(len(self.calls), len(self.answers)) - 1]
        page = Page(url, self.hops[-1] if self.hops else url, status, html, mode, error)
        page.retry_after = after[0] if after else None
        return page


def run(engine, robots=b"", pages=1, needs_browser=False, etag="", **settings):
    now = [0.0]

    async def sleep(pause):
        now[0] += pause

    async def lookup(host):
        return ["10.0.0.1"] if host == "inside.vn" else ["8.8.8.8"]

    async def download(url):
        return 200, {}, robots

    settings = Settings(**settings)
    polite = Politeness(settings, lookup=lookup, download=download, sleep=sleep, clock=lambda: now[0])
    fetcher = Fetcher(settings, engine=engine, polite=polite)
    fetcher.now = now

    async def go():
        async with fetcher:
            return [await fetcher.get(URL, needs_browser=needs_browser, etag=etag) for _ in range(pages)]
    return asyncio.run(go())[-1], fetcher


def test_plain_page():
    engine = FakeEngine((200, ARTICLE, ""))
    page, fetcher = run(engine, etag="e1")
    assert page.html == ARTICLE and not page.error
    assert engine.calls == [("http", "e1")]
    assert fetcher.now[0] == pytest.approx(1.1)  # after robots.txt; the guard does not wait a second time


def test_robots_stops_before_the_engine():
    engine = FakeEngine((200, ARTICLE, ""))
    assert run(engine, b"User-agent: *\nDisallow: /bai")[0].error == "robots"
    assert not engine.calls


@pytest.mark.parametrize("hop, error", [("http://inside.vn/", "private-address"), ("https://b.vn/no", "robots"), ("https://b.vn/ok", "")])
def test_redirect_hops_are_checked(hop, error):
    assert run(FakeEngine((200, ARTICLE, ""), hops=[hop]), b"User-agent: *\nDisallow: /no")[0].error == error


def test_redirect_hop_waits():
    assert run(FakeEngine((200, ARTICLE, ""), hops=["https://www.a.vn/x"]))[1].now[0] == pytest.approx(3.3)


@pytest.mark.parametrize("bad", [(503, "", "http-503"), (0, "", "timeout"), (0, "", "network"), (429, "", "http-429")])
def test_transient_errors_are_retried(bad):
    engine = FakeEngine(bad, (200, ARTICLE, ""))
    page, fetcher = run(engine)
    assert not page.error and len(engine.calls) == 2 and fetcher.now[0] >= 5

    engine = FakeEngine((500, "", "http-500"))
    assert run(engine)[0].error == "http-500" and len(engine.calls) == ATTEMPTS


def test_retry_after():
    assert run(FakeEngine((429, "", "http-429", "40"), (200, ARTICLE, "")))[1].now[0] >= 40


@pytest.mark.parametrize("bad, calls", [((403, "", "http-403"), 1), ((401, "", "http-401"), 1),
                                        ((429, "", "http-429"), 3), ((200, "", "challenge"), 1)])
def test_refusal_stops_the_host(bad, calls):
    engine = FakeEngine(bad)
    page, fetcher = run(engine, pages=3)
    assert page.error == "refused" and fetcher.polite.refused("a.vn") and len(engine.calls) == calls


@pytest.mark.parametrize("status, error", [(404, "http-404"), (200, "not-html"), (304, "")])
def test_final_answers(status, error):
    engine = FakeEngine((status, "", error))
    page, fetcher = run(engine)
    assert page.error == error and len(engine.calls) == 1 and not fetcher.polite.refused("a.vn")


def test_shell_goes_to_the_browser():
    engine = FakeEngine((200, SHELL, ""), (200, ARTICLE, ""))
    page, _ = run(engine, etag="e1")
    assert (page.mode, page.html) == ("browser", ARTICLE)
    assert engine.calls == [("http", "e1"), ("browser", "")]  # with the etag the browser could get a 304


def test_browser_switch():
    engine = FakeEngine((200, SHELL, ""))
    assert run(engine, browser=False)[0].html == SHELL and len(engine.calls) == 1
    engine = FakeEngine((200, ARTICLE, ""))
    run(engine, needs_browser=True)
    assert engine.calls == [("browser", "")]
    engine = FakeEngine((200, ARTICLE, ""))
    run(engine, needs_browser=True, browser=False)
    assert engine.calls == [("http", "")]


def test_no_browser_memory_is_not_the_sites_fault():
    page, fetcher = run(FakeEngine((200, SHELL, ""), (0, "", "low-memory")))
    assert page.error == "low-memory" and not fetcher.polite._host("a.vn").failures


@pytest.mark.parametrize("wall", WALLS)
def test_wall_is_never_rendered(wall):
    engine = FakeEngine((200, wall, ""))
    page, fetcher = run(engine, pages=2)
    assert is_wall(wall) and page.error == "refused" and page.html == ""
    assert engine.calls == [("http", "")] and fetcher.polite.refused("www.a.vn") == "bot wall"


def test_wall_in_the_browser():
    page, fetcher = run(FakeEngine((200, SHELL, ""), (200, WALLS[0], "")))
    assert page.error == "refused" and fetcher.polite.refused("a.vn")


def test_is_wall_and_is_shell():
    assert not is_wall(ARTICLE.replace("<p>", "<p>Checking your browser, xác nhận bạn không phải là robot. "))
    assert not is_wall(SHELL) and not is_wall("")
    assert is_shell(SHELL)
    assert not is_shell(ARTICLE)
    assert not is_shell("<html><body><p>Trang ngắn không có mã.</p></body></html>")
    assert not is_shell("")
