"""Downloads one page, over plain HTTP or in a headless Chromium. Robots and pacing between pages are the caller's job."""
from __future__ import annotations

import asyncio
import codecs
import contextlib
import ipaddress
import re
import socket
import time
from typing import Awaitable, Callable
from urllib.parse import urlsplit

import httpx
import psutil

from ml.crawler.model import Page
from ml.crawler.settings import USER_AGENT, Settings

Guard = Callable[[str], Awaitable[str]]

MAX_HOPS = 5            # redirects followed for one request
MAX_NAVIGATIONS = 3     # documents one tab may load (some sites set a cookie by script, then reload)
MAX_TABS = 2            # tabs open at the same time
SETTLE = 6.0            # seconds a script-built page gets to produce its text
MIN_TEXT = 200          # characters that count as "the page has content"
REDIRECTS = {301, 302, 303, 307, 308}
HTML_TYPES = {"text/html", "application/xhtml+xml"}
WANTED = {"script", "xhr", "fetch"}     # what a tab may load besides its document
HEADERS = {
    "User-Agent": USER_AGENT,
    "Accept": "text/html,application/xhtml+xml;q=0.9,*/*;q=0.1",
    "Accept-Language": "vi,en;q=0.5",
}
CHROMIUM_ARGS = [
    "--disable-gpu", "--mute-audio", "--disable-extensions", "--disable-background-networking",
    "--blink-settings=imagesEnabled=false", "--js-flags=--max-old-space-size=512",
]
META_CHARSET = re.compile(rb"<meta[^>]{0,200}?charset\s*=\s*[\"']?\s*([\w.:-]+)", re.I)
CHALLENGE = re.compile(
    r"<title>\s*(?:just a moment|attention required|pardon our interruption)|cf-error-code|captcha-delivery\.com"
    r"|_incapsula_resource|sucuri website firewall|class=[\"'](?:g-recaptcha|h-captcha|cf-turnstile)", re.I)


class Stop(Exception):
    """The fetch ends here; the message becomes Page.error."""


def decode(body: bytes, charset: str = "") -> str:
    """Byte order mark, then the HTTP header, then <meta>, then UTF-8, then the old Vietnamese code page."""
    for mark, name in ((codecs.BOM_UTF8, "utf-8-sig"), (codecs.BOM_UTF16_LE, "utf-16"), (codecs.BOM_UTF16_BE, "utf-16")):
        if body.startswith(mark):
            return body.decode(name, "replace")
    meta = META_CHARSET.search(body[:4096])
    for name in (charset, meta[1].decode("ascii", "ignore") if meta else ""):
        with contextlib.suppress(LookupError, ValueError):
            if name:
                return body.decode(name, "replace")
    try:
        return body.decode("utf-8")
    except UnicodeDecodeError:
        return body.decode("cp1258", "replace")


def is_challenge(html: str) -> bool:
    """A captcha or "checking your browser" page. Only short pages: a long one is an article that mentions it."""
    return len(html) < 30_000 and bool(CHALLENGE.search(html))


class Engine:
    """`guard(url)` runs before every request, redirects included; a non-empty answer blocks it and becomes the error.

    Private addresses are refused even without a guard. `allow_private=True` is for tests against a local server.
    """

    def __init__(self, settings: Settings, guard: Guard | None = None, allow_private: bool = False):
        self.settings = settings
        self.guard = guard
        self.allow_private = allow_private
        self._client: httpx.AsyncClient | None = None
        self._gate: asyncio.Server | None = None
        self._gate_url = ""
        self._playwright = None
        self._browser = None
        self._starting = asyncio.Lock()
        self._tabs = asyncio.Semaphore(MAX_TABS)
        self._rendered = 0

    async def __aenter__(self) -> "Engine":
        self._gate = await asyncio.start_server(self._tunnel, "127.0.0.1", 0)
        self._gate_url = f"http://127.0.0.1:{self._gate.sockets[0].getsockname()[1]}"
        self._client = httpx.AsyncClient(headers=HEADERS, proxy=self._gate_url, trust_env=False,
                                         timeout=self.settings.timeout, follow_redirects=False)
        return self

    async def __aexit__(self, *exc) -> None:
        for close in (self._browser and self._browser.close, self._playwright and self._playwright.stop,
                      self._client and self._client.aclose):
            if close:
                with contextlib.suppress(Exception):
                    await close()
        if self._gate:
            self._gate.close()
            getattr(self._gate, "close_clients", lambda: None)()  # Python 3.13 and later
        self._browser = self._playwright = self._client = self._gate = None

    async def fetch(self, url: str, mode: str = "http", etag: str = "", last_modified: str = "") -> Page:
        """Never raises. An unchanged page comes back as status 304 with empty html and no error."""
        page = Page(url=url, final_url=url, mode=mode)
        headers = {}
        if etag:
            headers["If-None-Match"] = etag
        if last_modified:
            headers["If-Modified-Since"] = last_modified
        started = time.monotonic()
        try:
            if mode == "browser":
                async with self._tabs:
                    started = time.monotonic()
                    await self._render(page, headers)
            else:
                async with asyncio.timeout(self.settings.timeout):
                    await self._document(page, url, headers)
        except Stop as stop:
            page.error = str(stop)
        except (TimeoutError, httpx.TimeoutException):
            page.error = "timeout"
        except httpx.InvalidURL:
            page.error = "bad-url"
        except httpx.HTTPError:
            page.error = "network"
        except Exception as error:
            page.error = f"engine-{type(error).__name__}"
        if page.error:
            page.html = ""
        page.elapsed_ms = int((time.monotonic() - started) * 1000)
        return page

    # Address checks

    async def _addresses(self, host: str, port: int) -> list[str]:
        try:
            found = await asyncio.get_running_loop().getaddrinfo(host, port, type=socket.SOCK_STREAM)
        except (OSError, UnicodeError):
            raise Stop("dns") from None
        addresses = list(dict.fromkeys(row[4][0] for row in found))
        for address in addresses:
            ip = ipaddress.ip_address(address)
            if not self.allow_private and (not ip.is_global or ip.is_multicast):
                raise Stop("private-address")
        return addresses

    async def _allow(self, url: str) -> None:
        """Raises Stop when this URL may not be requested."""
        try:
            parts = urlsplit(url)
            host, port = parts.hostname, parts.port or (443 if parts.scheme == "https" else 80)
        except ValueError:
            raise Stop("bad-url") from None
        if parts.scheme not in ("http", "https") or not host:
            raise Stop("bad-url")
        await self._addresses(host, port)
        if self.guard and (reason := await self.guard(url)):
            raise Stop(reason)

    async def _tunnel(self, reader: asyncio.StreamReader, writer: asyncio.StreamWriter) -> None:
        """A proxy on localhost that every connection of httpx and Chromium goes through.

        It connects to the very address it checked, so neither a DNS answer that changes after the check nor
        a request Playwright does not show us (it hides redirected ones) can reach the local network.
        """
        upstream = None
        try:
            async with asyncio.timeout(self.settings.timeout):
                line, _, rest = (await reader.readuntil(b"\r\n\r\n")).partition(b"\r\n")
                method, target, _ = line.decode("latin-1").split(" ")
                connect = method == "CONNECT"
                parts = urlsplit(f"//{target}" if connect else target)
                port = parts.port or (443 if connect else 80)
                for address in await self._addresses(parts.hostname or "", port):
                    with contextlib.suppress(OSError, TimeoutError):
                        async with asyncio.timeout(5):
                            source, upstream = await asyncio.open_connection(address, port)
                        break
            if upstream is None:
                return
            if connect:
                writer.write(b"HTTP/1.1 200 OK\r\n\r\n")
            else:
                # One request per connection: a second one could name another host.
                path = (parts.path or "/") + (f"?{parts.query}" if parts.query else "")
                kept = [row for row in rest.split(b"\r\n")
                        if row and not row.lower().startswith((b"connection:", b"proxy-"))]
                upstream.write(b"\r\n".join([f"{method} {path} HTTP/1.1".encode("latin-1"), *kept,
                                             b"Connection: close", b"", b""]))
            pipes = [asyncio.create_task(_pipe(reader, upstream)), asyncio.create_task(_pipe(source, writer))]
            try:
                await asyncio.wait(pipes, return_when=asyncio.FIRST_COMPLETED)
            finally:
                for pipe in pipes:
                    pipe.cancel()
        except (Stop, OSError, ValueError, TimeoutError, asyncio.IncompleteReadError, asyncio.LimitOverrunError):
            pass
        finally:
            for side in (writer, upstream):
                if side:
                    side.close()

    # HTTP

    async def _document(self, page: Page, url: str, headers: dict[str, str]) -> list[str]:
        """Fills `page` from the network, following redirects. Returns the Set-Cookie headers."""
        for hop in range(MAX_HOPS + 1):
            page.final_url = url
            if hop and urlsplit(url).netloc == host:
                await asyncio.sleep(self.settings.delay)
            host = urlsplit(url).netloc
            await self._allow(url)
            async with self._client.stream("GET", url, headers=headers) as response:
                page.status = response.status_code
                page.etag = response.headers.get("etag", "")
                page.last_modified = response.headers.get("last-modified", "")
                # Not a field of Page; polite.py can read it with getattr.
                page.retry_after = response.headers.get("retry-after")
                if page.status in REDIRECTS and "location" in response.headers:
                    url = str(httpx.URL(url).join(response.headers["location"]).copy_with(fragment=None))
                    if urlsplit(url).netloc != host:
                        headers = {k: v for k, v in headers.items() if k != "Cookie"}
                    continue
                if page.status == 304:
                    return []
                if page.status != 200:
                    raise Stop(f"http-{page.status}")
                page.html = await self._body(response)
                if is_challenge(page.html):
                    raise Stop("challenge")
                return response.headers.get_list("set-cookie")
        raise Stop("too-many-redirects")

    async def _body(self, response: httpx.Response) -> str:
        kind = response.headers.get("content-type", "").split(";")[0].strip().lower()
        if (kind and kind not in HTML_TYPES) or "attachment" in response.headers.get("content-disposition", "").lower():
            raise Stop("not-html")
        limit = self.settings.max_bytes
        if int(response.headers.get("content-length") or 0) > limit:
            raise Stop("too-large")
        body = bytearray()
        async for chunk in response.aiter_bytes():
            body += chunk
            if len(body) > limit:
                raise Stop("too-large")
        if not kind and b"<html" not in body[:1024].lower() and b"<!doctype html" not in body[:1024].lower():
            raise Stop("not-html")
        return decode(bytes(body), response.charset_encoding or "")

    # Browser

    def _refusal(self) -> str:
        """Why the browser may not be used now, or ""."""
        if not self.settings.browser:
            return "browser-off"
        if self._rendered >= self.settings.max_browser_pages:
            return "browser-limit"
        running = self._browser and self._browser.is_connected()
        if not running and psutil.virtual_memory().available < self.settings.min_free_ram_gb * 1024 ** 3:
            return "low-memory"
        return ""

    async def _chromium(self):
        async with self._starting:
            if not (self._browser and self._browser.is_connected()):
                try:
                    if not self._playwright:
                        from playwright.async_api import async_playwright
                        self._playwright = await async_playwright().start()
                    self._browser = await self._playwright.chromium.launch(
                        headless=True, args=CHROMIUM_ARGS, proxy={"server": self._gate_url})
                except Exception:
                    raise Stop("browser-failed") from None
            return self._browser

    async def _render(self, page: Page, headers: dict[str, str]) -> None:
        if reason := self._refusal():
            raise Stop(reason)
        # The document comes over HTTP first, so 304, 404 and non-HTML answers never open a tab.
        async with asyncio.timeout(self.settings.timeout) as clock:
            cookies = await self._document(page, page.url, headers)
            if page.status == 304:
                return
            clock.reschedule(None)      # starting Chromium does not count as the page's time
            browser = await self._chromium()
            clock.reschedule(asyncio.get_running_loop().time() + self.settings.timeout)
            self._rendered += 1
            context = await browser.new_context(user_agent=USER_AGENT, locale="vi-VN",
                                                service_workers="block", accept_downloads=False)
            try:
                await _Tab(self, page, context).run(cookies)
            finally:
                with contextlib.suppress(Exception):
                    await context.unroute_all(behavior="ignoreErrors")
                    await context.close()
        if len(page.html) > self.settings.max_bytes:
            raise Stop("too-large")
        if is_challenge(page.html):
            raise Stop("challenge")


class _Tab:
    """One page being rendered. All its requests are answered here, not by Chromium's own network stack."""

    def __init__(self, engine: Engine, page: Page, context):
        self.engine, self.page, self.context = engine, page, context
        self.navigations = 0
        self.loading = 0
        self.failed = ""

    async def run(self, cookies: list[str]) -> None:
        from playwright.async_api import Error

        self.cookies = cookies
        self.tab = await self.context.new_page()
        await self.context.route("**/*", self._route)
        await self.context.route_web_socket("**/*", lambda socket: socket.close())
        with contextlib.suppress(Error):    # a page that reloads itself interrupts goto; _settle sees the result
            await self.tab.goto(self.page.final_url, wait_until="domcontentloaded",
                                timeout=self.engine.settings.timeout * 1000)
        length = await self._settle()
        if self.failed:
            raise Stop(self.failed)
        if not length:
            raise Stop("empty")
        self.page.html = await self.tab.content()

    async def _settle(self) -> int:
        """Waits until the text is there and has stopped growing. Returns its length."""
        length, end = 0, time.monotonic() + SETTLE
        while time.monotonic() < end and not self.failed:
            before = length
            try:
                length = await self.tab.evaluate("document.body ? document.body.innerText.trim().length : 0")
            except Exception:       # between two documents
                length = 0
            if length >= MIN_TEXT and length == before and not self.loading:
                break
            await asyncio.sleep(0.3)
        return length

    async def _route(self, route) -> None:
        request = route.request
        self.loading += 1
        try:
            if request.is_navigation_request():
                if request.frame != self.tab.main_frame or request.method != "GET":
                    await route.abort()
                else:
                    await self._navigate(route)
            elif request.resource_type in WANTED:
                await self._load(route)
            else:
                await route.abort()
        except Exception:       # blocked, failed, or the tab is already closed
            with contextlib.suppress(Exception):
                await route.abort()
        finally:
            self.loading -= 1

    async def _navigate(self, route) -> None:
        self.navigations += 1
        if self.navigations > MAX_NAVIGATIONS:
            self.failed = "too-many-redirects"
            raise Stop(self.failed)
        if self.navigations > 1:
            url = route.request.url
            jar = await self.context.cookies(url)
            await asyncio.sleep(self.engine.settings.delay)
            headers = {"Cookie": "; ".join(f"{c['name']}={c['value']}" for c in jar)} if jar else {}
            try:
                self.cookies = await self.engine._document(self.page, url, headers)
            except Exception as error:
                self.failed = str(error) if isinstance(error, Stop) else "network"
                raise
        headers = {"content-type": "text/html; charset=utf-8"}
        if self.cookies:
            headers["set-cookie"] = "\n".join(self.cookies)
        await route.fulfill(status=200, headers=headers, body=self.page.html)

    async def _load(self, route) -> None:
        """Follows redirects by hand, because Playwright does not route the later hops."""
        url, method = route.request.url, route.request.method
        for _ in range(MAX_HOPS + 1):
            await self.engine._allow(url)
            response = await route.fetch(url=url, method=method, max_redirects=0,
                                         timeout=self.engine.settings.timeout * 1000)
            if response.status not in REDIRECTS or "location" not in response.headers:
                return await route.fulfill(response=response)
            url = str(httpx.URL(url).join(response.headers["location"]))
            if response.status not in (307, 308) and method != "HEAD":
                method = "GET"
        raise Stop("too-many-redirects")


async def _pipe(source: asyncio.StreamReader, target: asyncio.StreamWriter) -> None:
    with contextlib.suppress(OSError):
        while data := await source.read(65536):
            target.write(data)
            await target.drain()
