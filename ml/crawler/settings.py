"""Name and limits of the fetcher."""
from __future__ import annotations

from dataclasses import dataclass

USER_AGENT = "TuringScholarBot/1.0 (educational research index)"
AGENT_TOKEN = "turingscholarbot"


@dataclass(frozen=True)
class Settings:
    delay: float = 1.1          # seconds between two requests to one host
    concurrency: int = 6        # hosts fetched at the same time
    timeout: float = 20.0       # seconds for one page
    max_bytes: int = 4_000_000
    browser: bool = True        # allow the browser for pages that need JavaScript
    max_browser_pages: int = 20
    min_free_ram_gb: float = 2.0  # below this the browser is not started
