"""Local server only. The browser tests run when CRAWLER_BROWSER_TESTS=1."""
import asyncio
import gzip
import os
import threading
import time
from dataclasses import replace
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import pytest

from ml.crawler.engine import Engine, decode, is_challenge
from ml.crawler.settings import USER_AGENT, Settings

FAST = Settings(delay=0, timeout=10, max_bytes=100_000, min_free_ram_gb=0.5)
TEXT = "Tiếng Việt có dấu. " * 20
HTML = f"<!doctype html><html><body><p>{TEXT}</p></body></html>"
JS_PAGE = """<html><body><div id=a></div><img src=/pic.png><iframe src=/frame></iframe><script src=/hop.js></script>
<script>fetch('/secret').catch(() => {}); fetch('/hop-secret').catch(() => {});
navigator.serviceWorker && navigator.serviceWorker.register('/sw.js').catch(() => {});</script></body></html>"""
RELOAD = "<html><body><script>document.cookie='seen=1';location.reload()</script></body></html>"
ROUTES = {
    "/ok": (200, {"Content-Type": "text/html; charset=utf-8", "ETag": '"v1"', "Last-Modified": "Mon, 01 Jun 2026 00:00:00 GMT"}, HTML.encode()),
    "/start": (302, {"Location": "/middle"}, b""),
    "/middle": (301, {"Location": "/ok#part"}, b""),
    "/loop": (302, {"Location": "/loop"}, b""),
    "/to-file": (302, {"Location": "file:///c:/windows/win.ini"}, b""),
    "/to-secret": (302, {"Location": "/secret"}, b""),
    "/secret": (200, {"Content-Type": "text/html"}, HTML.encode()),
    "/pdf": (200, {"Content-Type": "application/pdf"}, b"%PDF"),
    "/untyped": (200, {}, b"plain words"),
    "/big": (200, {"Content-Type": "text/html"}, b"x" * 200_000),
    "/bomb": (200, {"Content-Type": "text/html", "Content-Encoding": "gzip"}, gzip.compress(b"x" * 5_000_000)),
    "/busy": (429, {"Retry-After": "30"}, b"slow down"),
    "/captcha": (200, {"Content-Type": "text/html"}, b"<html><title>Just a moment...</title></html>"),
    "/js": (200, {"Content-Type": "text/html"}, JS_PAGE.encode()),
    "/hop.js": (302, {"Location": "/real.js"}, b""),
    "/hop-secret": (302, {"Location": "/secret"}, b""),
    "/real.js": (200, {"Content-Type": "text/javascript; charset=utf-8"},
                 f"setTimeout(() => a.textContent = '{TEXT}', 500)".encode()),
}


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        self.server.seen.append((self.path, self.headers))
        if self.path == "/slow":
            time.sleep(3)
        status, headers, body = ROUTES.get(self.path, (404, {}, b""))
        if self.path == "/ok" and self.headers.get("If-None-Match") == '"v1"':
            status, body = 304, b""
        if self.path == "/reload":
            seen = "seen=1" in (self.headers.get("Cookie") or "")
            status, headers, body = 200, {"Content-Type": "text/html"}, (HTML if seen else RELOAD).encode()
        self.send_response(status)
        for name, value in headers.items():
            self.send_header(name, value)
        if status != 304:
            self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        try:
            self.wfile.write(body)
        except OSError:
            pass

    def log_message(self, *args):
        pass


@pytest.fixture
def server():
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.seen = []
    server.url = f"http://127.0.0.1:{server.server_port}"
    threading.Thread(target=server.serve_forever, daemon=True).start()
    yield server
    server.shutdown()
    server.server_close()


def get(url, settings=FAST, guard=None, allow_private=True, **options):
    async def run():
        async with Engine(settings, guard, allow_private) as engine:
            return await engine.fetch(url, **options)
    return asyncio.run(run())


def test_page(server):
    page = get(server.url + "/ok")
    assert (page.error, page.status, page.etag) == ("", 200, '"v1"')
    assert page.last_modified and page.html == HTML
    assert server.seen[0][1]["User-Agent"] == USER_AGENT


def test_not_modified(server):
    page = get(server.url + "/ok", etag='"v1"', last_modified="Mon, 01 Jun 2026 00:00:00 GMT")
    assert (page.status, page.error, page.html) == (304, "", "")
    assert "If-Modified-Since" in server.seen[0][1]


def test_guard_sees_every_hop(server):
    asked = []

    async def guard(url):
        asked.append(url.removeprefix(server.url))
        return "refused" if url.endswith("/secret") else ""

    page = get(server.url + "/start", guard=guard)
    assert page.final_url == server.url + "/ok" and page.html
    assert asked == ["/start", "/middle", "/ok"]
    assert get(server.url + "/to-secret", guard=guard).error == "refused"
    assert "/secret" not in [path for path, _ in server.seen]


@pytest.mark.parametrize("path, error", [
    ("/missing", "http-404"), ("/busy", "http-429"), ("/pdf", "not-html"), ("/untyped", "not-html"),
    ("/big", "too-large"), ("/bomb", "too-large"), ("/loop", "too-many-redirects"), ("/to-file", "bad-url"),
    ("/captcha", "challenge"),
])
def test_errors(server, path, error):
    page = get(server.url + path)
    assert (page.error, page.html) == (error, "")
    if path == "/busy":
        assert page.retry_after == "30"


def test_timeout(server):
    assert get(server.url + "/slow", replace(FAST, timeout=0.5)).error == "timeout"


def test_never_raises(server):
    async def broken(url):
        raise RuntimeError("bug")

    assert get(server.url + "/ok", guard=broken).error == "engine-RuntimeError"
    for url in ("", "not a url", "ftp://example.com/", "http://", "http://[", "http://a:99999/"):
        assert get(url).error, url
    assert get("http://127.0.0.1:1/").error == "network"


@pytest.mark.parametrize("host", ["127.0.0.1", "localhost", "10.0.0.1", "169.254.169.254", "[::1]", "[::ffff:127.0.0.1]"])
def test_private_address(host):
    assert get(f"http://{host}/", allow_private=False).error == "private-address"


def test_address_that_changes_after_the_check(server):
    """The gate checks again, so a name that turns private after the first answer is still refused."""
    async def run():
        async with Engine(FAST) as engine:
            async def allow(url):
                pass
            engine._allow = allow
            return await engine.fetch(server.url + "/ok")
    assert asyncio.run(run()).error == "network"
    assert server.seen == []


def test_browser_is_refused_before_any_request(server):
    url = server.url + "/ok"
    assert get(url, replace(FAST, browser=False), mode="browser").error == "browser-off"
    assert get(url, replace(FAST, max_browser_pages=0), mode="browser").error == "browser-limit"
    assert get(url, replace(FAST, min_free_ram_gb=10_000), mode="browser").error == "low-memory"
    assert server.seen == []


def test_decode():
    assert decode(TEXT.encode()) == TEXT
    assert decode("\ufeffChào".encode()) == "Chào"
    assert decode("é".encode("latin-1"), "latin-1") == "é"
    assert decode(b'<meta charset="iso-8859-1">\xe9').endswith("é")
    assert decode("Chào".encode(), "no-such-charset") == "Chào"
    assert decode("đường".encode("cp1258", "ignore")).startswith("đ")


def test_challenge_only_on_short_pages():
    assert is_challenge("<title>Just a moment...</title>")
    assert not is_challenge(HTML)
    assert not is_challenge("<title>Just a moment...</title>" + "x" * 40_000)


browser_test = pytest.mark.skipif(os.environ.get("CRAWLER_BROWSER_TESTS") != "1", reason="needs Chromium")


@browser_test
def test_browser_renders_and_guards_subrequests(server):
    async def guard(url):
        return "refused" if url.endswith("/secret") else ""

    page = get(server.url + "/js", guard=guard, mode="browser")
    assert page.error == "" and TEXT.strip() in page.html
    paths = [path for path, _ in server.seen]
    assert "/real.js" in paths and "/hop-secret" in paths
    assert not {"/secret", "/pic.png", "/frame", "/sw.js"} & set(paths)
    assert all(headers["User-Agent"] == USER_AGENT for _, headers in server.seen)


@browser_test
def test_browser_reload_with_cookie_and_page_limit(server):
    async def run():
        async with Engine(replace(FAST, max_browser_pages=1), allow_private=True) as engine:
            first = await engine.fetch(server.url + "/reload", mode="browser")
            return first, await engine.fetch(server.url + "/ok", mode="browser")
    first, second = asyncio.run(run())
    assert first.error == "" and TEXT.strip() in first.html
    assert second.error == "browser-limit"


@browser_test
def test_gate_stops_chromium_itself(server):
    """Without our routing, Chromium still cannot reach a private address."""
    async def run():
        async with Engine(FAST) as engine:
            tab = await (await engine._chromium()).new_page()
            with pytest.raises(Exception):
                await tab.goto(server.url + "/ok")
    asyncio.run(run())
    assert server.seen == []
