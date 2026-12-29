"""Runs the sources side by side. Each keeps its own place in the store, so a run can be stopped at any time and a
later one goes on; a source that fails does not stop the others."""
from __future__ import annotations

import threading
import time
import traceback

from ml.scholar.sources import acl, arxiv_oai, dblp, openalex, sites
from ml.scholar.store import Store


def run(names: list[str], store: Store | None = None, wait: bool = False, log=print) -> list[str]:
    """-> the names of the sources that failed."""
    store = store or Store()
    downloads = store.root / "downloads"
    sources = {
        "events": lambda say: sites.crawl(store, say),
        "acl": lambda say: acl.crawl(store, downloads, say),
        "dblp": lambda say: dblp.crawl(store, downloads, say),
        "arxiv": lambda say: arxiv_oai.crawl(store, say),
        "openalex": lambda say: openalex.crawl(store, say, wait=wait),
    }
    failed: list[str] = []

    def one(name: str) -> None:
        def say(message: str) -> None:
            log(f"{time.strftime('%H:%M:%S')} [{name}] {message}")

        try:
            sources[name](say)
        except Exception:  # noqa: BLE001 - whatever it is, the other sources go on
            say("lỗi:\n" + traceback.format_exc())
            failed.append(name)

    threads = [threading.Thread(target=one, args=(name,), name=name, daemon=True) for name in names if name in sources]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    return failed


SOURCES = ["events", "acl", "dblp", "arxiv", "openalex"]
