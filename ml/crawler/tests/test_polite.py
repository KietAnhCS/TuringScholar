import asyncio
import time
from datetime import datetime, timedelta, timezone
from email.utils import format_datetime

import pytest

from ml.crawler import polite
from ml.crawler.polite import Politeness, Robots, public, seconds
from ml.crawler.settings import Settings


class Clock:
    def __init__(self):
        self.now = 100.0

    def __call__(self):
        return self.now

    async def sleep(self, pause):
        self.now += pause
        await asyncio.sleep(0)


def make(robots=(200, {}, b""), addresses=("8.8.8.8",), **settings):
    """robots: one answer, a list used in order, or a dict by URL."""
    clock, calls = Clock(), []

    async def lookup(host):
        found = addresses.get(host, ["8.8.8.8"]) if isinstance(addresses, dict) else addresses
        if isinstance(found, Exception):
            raise found
        return list(found)

    async def download(url):
        calls.append((clock.now, url))
        if isinstance(robots, dict):
            return robots[url]
        return robots[min(len(calls), len(robots)) - 1] if isinstance(robots, list) else robots

    p = Politeness(Settings(**settings), lookup=lookup, download=download, sleep=clock.sleep, clock=clock)
    p.calls = calls
    return p


def check(p, url="https://a.vn/x"):
    return asyncio.run(p.check(url))


@pytest.mark.parametrize("rules, path, allowed", [
    ("Disallow: /", "/x", False),
    ("Disallow:", "/x", True),
    ("Disallow: /a\nAllow: /a/b", "/a/b/c", True),
    ("Allow: /a/b\nDisallow: /a", "/a/c", False),
    ("Disallow: /a\nAllow: /a", "/a", True),
    ("Disallow: /*.pdf$", "/x/y.pdf", False),
    ("Disallow: /*.pdf$", "/x/y.pdf?a=1", True),
    ("Disallow: /*?print=", "/x?print=1", False),
    ("Disallow: /a*b*b$", "/ab", True),
    ("Disallow: /a*b*b$", "/axbyb", False),
    ("Disallow: /tin-tức", "/tin-t%e1%bb%a9c/1", False),
    ("Disallow: /%7Ejoe", "/~joe", False),
    ("Disallow: /x$", "/xy", True),
])
def test_robots_rules(rules, path, allowed):
    assert Robots(f"User-agent: *\n{rules}").allowed("https://a.vn" + path) is allowed


def test_robots_groups():
    text = ("User-agent: other\nUser-Agent: TuringScholarBot/2.0\nCrawl-delay: 5\nDisallow: /me # note\n\n"
            "User-agent: *\nDisallow: /\n\nUser-agent: turingscholarbot\nDisallow: /too")
    robots = Robots(text)
    assert robots.delay == 5
    assert [robots.allowed("https://a.vn" + p) for p in ("/x", "/me", "/too")] == [True, False, False]


def test_hostile_pattern_is_fast():
    start = time.perf_counter()
    assert Robots("User-agent: *\nDisallow: /" + "a*" * 2000 + "b$").allowed("https://a.vn/" + "a" * 5000)
    assert time.perf_counter() - start < 1


@pytest.mark.parametrize("address, ok", [
    ("8.8.8.8", True), ("2606:4700::1111", True), ("127.0.0.1", False), ("10.1.2.3", False), ("169.254.169.254", False),
    ("100.64.0.1", False), ("0.0.0.0", False), ("224.0.0.1", False), ("::1", False), ("fe80::1%eth0", False),
    ("fec0::1", False), ("::ffff:10.0.0.1", False), ("64:ff9b::7f00:1", False), ("64:ff9b::808:808", True)])
def test_public(address, ok):
    assert public(address) is ok


@pytest.mark.parametrize("url", ["ftp://a.vn/x", "file:///etc/passwd", "javascript:1", "", "https://", "https://a.vn:bad/",
                                 "https://user@a.vn/", "https://a.vn\\@b.vn/", "https://a.vn/x y", "http://[::1/"])
def test_bad_url(url):
    p = make()
    assert check(p, url) == "bad-url" and not p.calls


def test_every_address_must_be_public():
    assert check(make(addresses=["8.8.8.8", "10.0.0.1"])) == "private-address"
    assert check(make(addresses=[])) == "private-address"
    assert check(make(addresses={"a.vn": OSError()})) == "dns"


def test_robots_is_fetched_once_for_concurrent_callers():
    p = make((200, {}, b"User-agent: *\nDisallow: /private"))

    async def run():
        return await asyncio.gather(*(p.check(f"https://a.vn/{x}") for x in ("a", "b", "private")))
    assert asyncio.run(run()) == ["", "", "robots"]
    assert len(p.calls) == 1


@pytest.mark.parametrize("status, reason, refused", [
    (404, "", False), (410, "", False), (401, "refused", True), (403, "refused", True), (429, "refused", True),
    (503, "robots-unavailable", False), (0, "robots-unavailable", False)])
def test_robots_status(status, reason, refused):
    p = make((status, {}, b""))
    assert check(p) == reason
    assert bool(p.refused("www.a.vn")) is refused


def test_robots_recovers():
    assert check(make([(503, {}, b""), (200, {}, b"")])) == ""
    p = make([(0, {}, b""), (0, {}, b""), (200, {}, b"")])
    assert check(p) == "robots-unavailable"
    assert check(p) == "robots-unavailable" and len(p.calls) == 2
    p.clock.now += polite.ROBOTS_RETRY
    assert check(p) == ""


def test_robots_redirects():
    def to(url):
        return 301, {"Location": url}, b""
    p = make({"https://a.vn/robots.txt": to("https://www.a.vn/robots.txt"),
              "https://www.a.vn/robots.txt": (200, {}, b"User-agent: *\nDisallow: /x")})
    assert check(p) == "robots"
    assert p.calls[1][0] - p.calls[0][0] > 1.09  # the redirect waits its turn too

    p = make({"https://a.vn/robots.txt": to("http://inside.vn/")}, addresses={"inside.vn": ["192.168.1.1"]})
    assert check(p) == "robots-unavailable" and len(p.calls) == 1
    assert check(make({"https://a.vn/robots.txt": to("/robots.txt")})) == "robots-unavailable"
    assert check(make({"https://a.vn/robots.txt": to("file:///x")})) == "robots-unavailable"


def test_truncated_robots_drops_the_half_line():
    head = b"User-agent: *\nDisallow: /secret\nDisallow: /"
    p = make((200, {}, b"#" * (polite.ROBOTS_BYTES - len(head) - 1) + b"\n" + head))
    assert check(p) == "" and check(p, "https://a.vn/secret") == "robots"


def test_wait_spaces_concurrent_requests():
    p, starts = make(), []

    async def one(url):
        await p.wait(url)
        starts.append(p.clock.now)

    async def run():
        await asyncio.gather(*(one(f"https://{h}/{i}") for i in range(3) for h in ("a.vn", "www.a.vn")))
    asyncio.run(run())
    assert all(b - a >= 1.1 - 1e-9 for a, b in zip(starts, starts[1:]))


def test_wait_with_the_real_clock():
    p, starts = Politeness(Settings(delay=0.05)), []

    async def one(url):
        await p.wait(url)
        starts.append(time.monotonic())

    async def run():
        await asyncio.gather(*(one("https://a.vn/") for _ in range(4)))
        begin = time.monotonic()
        await asyncio.gather(*(p.wait(f"https://h{i}.vn/") for i in range(20)))
        assert time.monotonic() - begin < 0.05  # other hosts do not wait
    asyncio.run(run())
    assert all(b - a >= 0.045 for a, b in zip(starts, starts[1:]))


def pause_after(p, *reports):
    async def run():
        await p.wait("https://a.vn/")
        for r in reports:
            p.report("https://a.vn/", *r)
        start = p.clock.now
        await p.wait("https://a.vn/")
        return p.clock.now - start
    return asyncio.run(run())


def test_backoff():
    assert pause_after(make(), (200,)) == pytest.approx(1.1)
    assert pause_after(make(), (503,)) == pytest.approx(5)
    assert pause_after(make(), (503,), (0,)) == pytest.approx(10)
    assert pause_after(make(), (429, "30")) == pytest.approx(30)


def test_crawl_delay():
    p = make((200, {}, b"User-agent: *\nCrawl-delay: 7"))
    assert check(p) == ""
    assert pause_after(p, (200,)) == pytest.approx(7)
    assert check(make((200, {}, b"User-agent: *\nCrawl-delay: 3600"))) == "refused"


def test_report_refuses():
    def after(*reports):
        p = make()
        for r in reports:
            p.report("https://www.a.vn/x", *r)
        return p.refused("a.vn")
    assert after((403,)) and after((401,)) and after((451,))
    assert not after((404,), (429,), (429,)) and after((429,), (200,), (429,), (200,), (429,))
    assert not after(*[(500,)] * 7, (200,), (500,)) and after(*[(0,)] * 8)
    assert after((503, "86400"))


def test_waiters_leave_when_refused():
    p = make()

    async def run():
        await p.wait("https://a.vn/")
        p.report("https://a.vn/", 503, 200)
        p.report("https://a.vn/", 403)
        start = p.clock.now
        await p.wait("https://a.vn/")
        assert p.clock.now == start
        assert await p.check("https://a.vn/") == "refused"
    asyncio.run(run())


def test_retry_after():
    later = format_datetime(datetime.now(timezone.utc) + timedelta(seconds=90))
    assert 80 < seconds(later) <= 90
    assert [seconds(x) for x in ("5", 5, None, "", "soon", "-3")] == [5, 5, 0, 0, 0, 0]


def test_download_from_a_local_server(monkeypatch):
    monkeypatch.setattr(polite, "public", lambda address: True)
    seen = []

    async def answer(reader, writer):
        seen.append(await reader.readuntil(b"\r\n\r\n"))
        writer.write(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n" + b"x" * (polite.ROBOTS_BYTES + 9000))
        try:
            await writer.drain()
        except ConnectionError:
            pass
        writer.close()

    async def lookup(host):
        return ["127.0.0.1"]

    async def run():
        server = await asyncio.start_server(answer, "127.0.0.1", 0)
        port = server.sockets[0].getsockname()[1]
        p = Politeness(Settings(timeout=5), lookup=lookup)
        status, _, body = await p._download(f"http://a.vn:{port}/robots.txt")
        server.close()
        assert (status, len(body)) == (200, polite.ROBOTS_BYTES)
        assert f"Host: a.vn:{port}".encode() in seen[0] and b"TuringScholarBot" in seen[0]
        assert (await p._download(f"http://a.vn:{port}/robots.txt"))[0] == 0
    asyncio.run(run())


def test_download_checks_the_address_again():
    async def lookup(host):
        return ["127.0.0.1"]
    assert asyncio.run(Politeness(lookup=lookup)._download("http://a.vn/robots.txt"))[0] == 0
