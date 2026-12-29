"""One sentence out of two transcripts.

Gipformer writes Vietnamese well but spells foreign names by ear ("đo năm trăm"); Whisper writes them properly
("Donald Trump") but sometimes adds a word. So Whisper is believed only where it wrote a foreign word."""
from __future__ import annotations

import re

from modules.asr.hotwords import _foreign


def merge(slots: list[dict], tokens: list[str], whisper: str) -> str:
    """The transcript to show and search with."""
    # The slots are lower case; the capitals of a name help to recognise it later.
    written = {w.lower(): w for w in re.findall(r"[^\W_]+", whisper)}
    out, at = [], 0
    for slot in slots:
        ours, theirs = slot["options"]["main"], slot["options"]["alt_whisper"]
        out += tokens[at:slot["start"]]
        foreign = any(_foreign(word) for word in theirs.split())
        out += [written.get(w, w) for w in theirs.split()] if foreign else ours.split()
        at = slot["end"]
    return " ".join(out + tokens[at:])

