"""When a URL may be fetched, and how fast: robots.txt, public addresses only, one request per host at a time."""
from __future__ import annotations

import asyncio
import ipaddress
import re
import socket
import time
from dataclasses import dataclass, field
from datetime import datetime, timezone
from email.utils import parsedate_to_datetime
from urllib.parse import quote, urljoin, urlsplit

import httpx

from .settings import AGENT_TOKEN, USER_AGENT, Settings

ROBOTS_BYTES = 512_000          # RFC 9309 asks for at least 500 KiB
ROBOTS_TTL = 24 * 3600.0
ROBOTS_RETRY = 300.0            # an unavailable robots.txt is asked for again after this
ROBOTS_REDIRECTS = 5
MAX_WAIT = 300.0                # a site asking for a longer pause is left alone for this run
MAX_CRAWL_DELAY = 60.0
MAX_BACKOFF = 60.0
MAX_429 = 3
MAX_FAILURES = 8
REFUSALS = (401, 403, 451)


def _normal(text: str) -> str:
    """Same percent-encoding on both sides, so /tin-tức matches /tin-t%e1%bb%a9c."""
    def fix(match):
        char = chr(int(match[0][1:], 16))
        return char if re.match(r"[A-Za-z0-9._~-]", char) else match[0].upper()
    return re.sub(r"%[0-9a-fA-F]{2}", fix, quote(text, safe="%/:?#[]@!$&'()*+,;=~"))


def _matches(pattern: str, path: str) -> bool:
    # No regex: a robots.txt with many "*" could make one backtrack for minutes.
    exact = pattern.endswith("$")
    first, *rest = pattern[:-1].split("*") if exact else pattern.split("*")
    if not path.startswith(first):
        return False
    if not rest:
        return not exact or path == first
    at, last = len(first), rest.pop() if exact else ""
    for piece in rest:
        at = path.find(piece, at)
        if at < 0:
            return False
        at += len(piece)
    return path.endswith(last) and len(path) - len(last) >= at


class Robots:
    """RFC 9309: the longest matching rule wins, "allow" on a tie.
    urllib.robotparser is not used: on many Python versions its first matching rule wins."""

    def __init__(self, text: str = "", token: str = AGENT_TOKEN):
        groups: dict[str, list[tuple[str, bool]]] = {}
        delays: dict[str, float] = {}
        agents: list[str] = []
        open_group = False
        for line in text.lstrip("\ufeff").splitlines():
            key, sep, value = line.split("#", 1)[0].partition(":")
            key, value = key.strip().lower(), value.strip()
            if not sep:
                continue
            if key == "user-agent":
                if not open_group:
                    agents = []
                open_group = True
                agents.append(value.lower().split("/")[0].strip())
                groups.setdefault(agents[-1], [])
            elif key in ("allow", "disallow", "crawl-delay"):
                open_group = False
                for agent in agents:
                    if key == "crawl-delay":
                        if re.fullmatch(r"\d+(\.\d+)?", value):
                            delays[agent] = float(value)
                    elif value:
                        groups[agent].append((_normal(value), key == "allow"))
        name = token if token in groups else "*"
        self.rules = groups.get(name, [])
        self.delay = delays.get(name, 0.0)

    def allowed(self, url: str) -> bool:
        parts = urlsplit(url)
        path = _normal((parts.path or "/") + (f"?{parts.query}" if parts.query else ""))
        return max(((len(p), allow) for p, allow in self.rules if _matches(p, path)), default=(0, True))[1]


def public(address: str) -> bool:
    ip = ipaddress.ip_address(address.split("%")[0])
    if ip.version == 6:
        if ip.is_site_local:
            return False
        if ip in ipaddress.ip_network("64:ff9b::/96"):  # NAT64 carries an IPv4 address
            ip = ipaddress.ip_address(int(ip) & 0xFFFFFFFF)
        else:
            ip = ip.ipv4_mapped or ip
    return ip.is_global and not ip.is_multicast


async def resolve(host: str) -> list[str]:
    infos = await asyncio.get_running_loop().getaddrinfo(host, None, type=socket.SOCK_STREAM)
    return list(dict.fromkeys(info[4][0] for info in infos))


def seconds(retry_after) -> float:
    """Retry-After is a number of seconds or an HTTP date."""
    text = str(retry_after or "").strip()
    if re.fullmatch(r"\d+(\.\d+)?", text):
        return float(text)
    try:
        when = parsedate_to_datetime(text)
    except (TypeError, ValueError):
        return 0.0
    if when.tzinfo is None:
        when = when.replace(tzinfo=timezone.utc)
    return max(0.0, (when - datetime.now(timezone.utc)).total_seconds())


def host_key(url_or_host: str) -> str:
    """www.example.vn and example.vn are one site for speed and refusals."""
    host = urlsplit(url_or_host).hostname if "://" in url_or_host else url_or_host
    return (host or "").lower().rstrip(".").removeprefix("www.")


@dataclass
class _Host:
    lock: asyncio.Lock = field(default_factory=asyncio.Lock)
    last: float = float("-inf")     # start of the latest request
    blocked_until: float = 0.0
    delay: float = 0.0              # Crawl-delay
    throttled: int = 0              # number of 429, never reset: each one also halves the speed
    failures: int = 0               # 5xx and network errors in a row
    refused: str = ""


class Politeness:
    def __init__(self, settings: Settings = Settings(), *, lookup=resolve, download=None,
                 sleep=asyncio.sleep, clock=time.monotonic):
        self.settings, self.lookup, self.sleep, self.clock = settings, lookup, sleep, clock
        self.download = download or self._download
        self._hosts: dict[str, _Host] = {}
        self._robots: dict[str, tuple[float, Robots | None]] = {}  # origin -> (expires, rules)
        self._robots_locks: dict[str, asyncio.Lock] = {}

    def _host(self, url_or_host: str) -> _Host:
        return self._hosts.setdefault(host_key(url_or_host), _Host())

    def refused(self, host: str) -> str:
        """Why this host is left alone, or "". Accepts a host or a URL."""
        state = self._hosts.get(host_key(host))
        return state.refused if state else ""

    def refuse(self, host: str, reason: str) -> None:
        state = self._host(host)
        state.refused = state.refused or reason

    async def check(self, url: str) -> str:
        """"" when allowed, else bad-url, refused, dns, private-address, robots or robots-unavailable."""
        if reason := await self._address(url):
            return reason
        parts = urlsplit(url)
        rules = await self._rules(f"{parts.scheme}://{parts.netloc.lower()}")
        if self.refused(url):
            return "refused"
        if rules is None:
            return "robots-unavailable"
        return "" if rules.allowed(url) else "robots"

    async def _address(self, url: str) -> str:
        try:
            parts = urlsplit(url)
            host, _ = parts.hostname, parts.port
        except ValueError:
            return "bad-url"
        if parts.scheme not in ("http", "https") or not host or "@" in parts.netloc or re.search(r"[\s\\]", url):
            return "bad-url"
        if self.refused(url):
            return "refused"
        try:
            found = await asyncio.wait_for(self.lookup(host), self.settings.timeout)
            return "" if found and all(map(public, found)) else "private-address"
        except (OSError, ValueError):  # ValueError: names IDNA cannot encode
            return "dns"

    async def wait(self, url: str) -> None:
        """Returns when a request to this host may start, and counts it as started."""
        state = self._host(url)
        async with state.lock:  # held while sleeping: callers leave one by one
            while not state.refused:
                delay = max(self.settings.delay, state.delay) * 2 ** state.throttled
                pause = max(state.last + delay, state.blocked_until) - self.clock()
                if pause <= 0:
                    break
                await self.sleep(pause)  # then look again: report() may have asked for more
            state.last = self.clock()

    def report(self, url: str, status: int, retry_after=None) -> None:
        """Outcome of one request. Status 0 is a network error or timeout."""
        state = self._host(url)
        if status in REFUSALS:
            self.refuse(url, f"HTTP {status}")
        elif status == 429 or status == 0 or status >= 500:
            state.failures += 1
            state.throttled += status == 429
            pause = max(seconds(retry_after), min(MAX_BACKOFF, 5.0 * 2 ** (state.failures - 1)))
            state.blocked_until = max(state.blocked_until, self.clock() + pause)
            if state.throttled >= MAX_429:
                self.refuse(url, f"HTTP 429 {state.throttled} times")
            elif state.failures >= MAX_FAILURES:
                self.refuse(url, f"{state.failures} failures in a row")
            elif pause > MAX_WAIT:
                self.refuse(url, f"HTTP {status} with Retry-After {pause:.0f}s")
        else:
            state.failures = 0

    async def _rules(self, origin: str) -> Robots | None:
        async with self._robots_locks.setdefault(origin, asyncio.Lock()):
            expires, rules = self._robots.get(origin, (float("-inf"), None))
            if self.clock() >= expires:
                rules = await self._load(origin)
                self._robots[origin] = (self.clock() + (ROBOTS_TTL if rules else ROBOTS_RETRY), rules)
                if rules:
                    state = self._host(origin)
                    state.delay = max(state.delay, rules.delay)
                    if rules.delay > MAX_CRAWL_DELAY:
                        self.refuse(origin, f"Crawl-delay {rules.delay:.0f}s")
            return rules

    async def _load(self, origin: str) -> Robots | None:
        """The rules, or None when the site gives no usable answer now (RFC 9309: then nothing is allowed)."""
        for _ in range(2):
            url = origin + "/robots.txt"
            for _ in range(ROBOTS_REDIRECTS + 1):
                if await self._address(url):
                    return None
                await self.wait(url)
                if self.refused(url):
                    return None
                status, headers, body = await self.download(url)
                self.report(url, status, headers.get("Retry-After"))
                if status not in (301, 302, 303, 307, 308):
                    break
                url = urljoin(url, headers.get("Location", ""))
            if status in (*REFUSALS, 429):
                self.refuse(origin, f"robots.txt HTTP {status}")
                return None
            if 200 <= status < 300:
                if len(body) >= ROBOTS_BYTES:
                    body = body[:body.rfind(b"\n") + 1]  # half a rule could forbid or allow too much
                return Robots(body.decode("utf-8-sig", "replace"))
            if 400 <= status < 500:
                return Robots()
            if 300 <= status < 400:
                return None
        return None

    async def _download(self, url: str):
        """(status, headers, body) of one request, redirects not followed. Status 0 on a network error."""
        async def get():
            target = httpx.URL(url)
            address = (await self.lookup(target.host))[0]
            if not public(address):
                raise OSError("private address")
            # Connects to the address just checked, so DNS cannot answer differently the second time.
            request = client.build_request("GET", target.copy_with(host=address), headers={
                "Host": target.netloc.decode(), "User-Agent": USER_AGENT},
                extensions={"sni_hostname": target.raw_host.decode()})
            response = await client.send(request, stream=True)
            body = b""
            async for chunk in response.aiter_bytes(16_384):
                body += chunk
                if len(body) >= ROBOTS_BYTES:
                    break
            await response.aclose()
            return response.status_code, response.headers, body[:ROBOTS_BYTES]

        limit = min(self.settings.timeout, 15.0)
        try:
            async with httpx.AsyncClient(timeout=limit, trust_env=False) as client:
                return await asyncio.wait_for(get(), limit)  # httpx only limits each read, not the total
        except (httpx.HTTPError, httpx.InvalidURL, OSError, ValueError, IndexError):
            return 0, {}, b""
