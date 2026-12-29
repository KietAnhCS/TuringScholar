"""What the fetcher returns. Standard library only, so any Python can import it."""
from __future__ import annotations

from dataclasses import dataclass


@dataclass
class Page:
    """What came back for one URL. `error` is "" on success."""
    url: str
    final_url: str = ""
    status: int = 0
    html: str = ""
    mode: str = "http"              # "http" or "browser"
    error: str = ""                 # "robots", "refused", "timeout", "private-address", "http-404", "not-html", ...
    elapsed_ms: int = 0
    etag: str = ""
    last_modified: str = ""
