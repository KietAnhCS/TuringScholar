"""One module per source. Each has crawl(store, ..., log) that adds records to the store and can be run again."""
from __future__ import annotations

import time
from pathlib import Path

import httpx

from ml.crawler.settings import USER_AGENT


def client(**options) -> httpx.Client:
    return httpx.Client(headers={"User-Agent": USER_AGENT}, timeout=httpx.Timeout(120, connect=30),
                        follow_redirects=True, **options)


def download(url: str, path: Path, log=print, max_age_days: float = 7) -> Path:
    """Fetches a published dump. A recent copy is reused; a broken download goes on where it stopped."""
    if path.is_file() and time.time() - path.stat().st_mtime < max_age_days * 86400:
        return path
    path.parent.mkdir(parents=True, exist_ok=True)
    part = path.with_name(path.name + ".part")
    for attempt in range(6):
        done = part.stat().st_size if part.is_file() else 0
        try:
            with client() as http, http.stream("GET", url, headers={"Range": f"bytes={done}-"} if done else {}) as got:
                got.raise_for_status()
                if done and got.status_code != 206:  # the server sends the whole file again
                    done = 0
                total = done + int(got.headers.get("content-length") or 0)
                step = next_note = max(total // 10, 1 << 20)
                with part.open("ab" if done else "wb") as file:
                    for chunk in got.iter_raw(1 << 16):
                        file.write(chunk)
                        done += len(chunk)
                        if done >= next_note:
                            log(f"tải {path.name}: {done >> 20}/{total >> 20} MB")
                            next_note += step
            if total and done < total:
                raise httpx.ReadError("incomplete download")
            part.replace(path)
            return path
        except httpx.HTTPError as error:
            log(f"tải {path.name} lỗi (lần {attempt + 1}): {error}")
            time.sleep(10 * (attempt + 1))
    raise OSError(f"không tải được {url}")
