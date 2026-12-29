"""One page, politely: permission, turn, download, outcome. Retries what may pass, renders only what needs it."""
from __future__ import annotations

import re

import lxml.html

from .engine import Engine
from .model import Page
from .polite import Politeness
from .settings import Settings

ATTEMPTS = 3
MIN_TEXT = 200          # characters; a real page has more in its menu alone
NETWORK = ("timeout", "network")
INVISIBLE = ("script", "style", "noscript", "template", "svg", "head")

# What vendors' block pages contain, besides the ones engine.is_challenge knows.
WALL = re.compile(
    r"cdn-cgi/challenge-platform/\S*orchestrate|__cf_chl_|checking (?:if the site|your browser)|verify(?:ing)? (?:that )?you are (?:a )?human"
    r"|_pxappid|px-cdn\.net|incapsula incident|kpsdk|reference\s*#\s*\d+\.[0-9a-f]+\.\d+|<title>\s*access denied"
    r"|(?:xác (?:minh|nhận|thực)|chứng minh)[^<]{0,40}không phải (?:là )?(?:robot|người máy)", re.I)
# A script that only sets a cookie and loads the page again checks for a browser.
COOKIE_CHECK = re.compile(r"document\.cookie\s*=.{0,2000}?location(?:\.reload|\.replace|\.href\s*=|\s*=)", re.I | re.S)


def visible_text(html: str) -> tuple[str, int]:
    """(text a reader sees, number of scripts)"""
    try:
        root = lxml.html.document_fromstring(html.encode("utf-8", "replace"), parser=lxml.html.HTMLParser(encoding="utf-8"))
    except (ValueError, lxml.etree.LxmlError):
        return "", 0
    scripts = len(root.xpath("//script"))
    hidden = " or ".join(f"ancestor::{tag}" for tag in INVISIBLE)
    return " ".join(" ".join(root.xpath(f"//text()[not({hidden})]")).split()), scripts


def is_wall(html: str) -> bool:
    """A captcha or browser check. A page with a real amount of text only mentions one."""
    wall = WALL.search(html)
    if not wall and not (len(html) < 5000 and COOKIE_CHECK.search(html)):
        return False
    text, _ = visible_text(html)
    return len(text) < (1000 if wall else MIN_TEXT)


def is_shell(html: str) -> bool:
    """Almost no text but scripts that would build it. Such pages need the browser."""
    text, scripts = visible_text(html)
    return scripts > 0 and len(text) < MIN_TEXT


class Fetcher:
    """An engine passed in is opened and closed by the caller; otherwise the Fetcher does both."""

    def __init__(self, settings: Settings, engine=None, polite: Politeness | None = None):
        self.settings = settings
        self.polite = polite or Politeness(settings)
        self._owned = engine is None
        self.engine = engine or Engine(settings, guard=self._guard)
        if getattr(self.engine, "guard", self) is None:
            self.engine.guard = self._guard
        self._waited: set[str] = set()

    async def __aenter__(self) -> "Fetcher":
        if self._owned:
            await self.engine.__aenter__()
        return self

    async def __aexit__(self, *exc) -> None:
        if self._owned:
            await self.engine.__aexit__(*exc)

    async def _guard(self, url: str) -> str:
        """Before every request of the engine: redirects and what a rendered page loads take turns as well."""
        reason = await self.polite.check(url)
        if not reason and url in self._waited:
            self._waited.discard(url)  # _once already waited, outside the engine's timeout
        elif not reason:
            await self.polite.wait(url)
            reason = "refused" if self.polite.refused(url) else ""
        return reason

    async def get(self, url: str, etag: str = "", last_modified: str = "", needs_browser: bool = False) -> Page:
        """Never raises for a bad page: look at Page.error. Status 304 has no error and no html."""
        if needs_browser and self.settings.browser:
            return await self._once(url, "browser", etag, last_modified)
        for _ in range(ATTEMPTS):
            page = await self._once(url, "http", etag, last_modified)
            if not (page.error in NETWORK or page.error == "http-429" or page.error.startswith("http-5")):
                break
        if self.settings.browser and not page.error and page.status == 200 and is_shell(page.html):
            page = await self._once(url, "browser")
        return page

    async def _once(self, url: str, mode: str, etag: str = "", last_modified: str = "") -> Page:
        reason = await self.polite.check(url)
        if not reason:
            await self.polite.wait(url)
            reason = "refused" if self.polite.refused(url) else ""  # by a request that finished meanwhile
        if reason:
            return Page(url=url, final_url=url, mode=mode, error=reason)
        self._waited.add(url)
        try:
            page = await self.engine.fetch(url, mode=mode, etag=etag, last_modified=last_modified)
        finally:
            self._waited.discard(url)

        where = page.final_url or url
        if page.error == "challenge" or (not page.error and is_wall(page.html)):
            self.polite.refuse(where, "bot wall")
        elif page.error in NETWORK:
            self.polite.report(where, 0)
        elif page.status:
            self.polite.report(where, page.status, getattr(page, "retry_after", None))
        if self.polite.refused(where) and (page.error or is_wall(page.html)):
            page.error, page.html = "refused", ""
        return page
