"""Vietnamese speech for the assistant's replies: VieNeu-TTS v3 Turbo on CPU (ONNX), so it takes no VRAM.

https://github.com/pnnbao97/VieNeu-TTS (Apache-2.0). The 8-bit model is the default; LIFEMATE_TTS=fp32 goes back to
the full one, for a processor without VNNI, where the small one can sound distorted. Downloaded on first use.
"""
from __future__ import annotations

import io
import os
import re
import wave
from collections.abc import Iterable, Iterator

import numpy as np

MAX_CHARS = 600  # a chat reply; longer text would keep the single-threaded server busy
RATE = 48_000
SHORTEST = 0.6   # seconds in one piece: every piece is a new player in the app
QUIET = 0.02     # below this share of full scale nobody hears a cut

DIGITS = ["không", "một", "hai", "ba", "bốn", "năm", "sáu", "bảy", "tám", "chín"]
SITES = {"vov.vn": "VOV", "dantri.com.vn": "Dân trí", "tuoitre.vn": "Tuổi Trẻ", "thanhnien.vn": "Thanh Niên", "nhandan.vn": "Nhân Dân",
         "vnexpress.net": "VnExpress", "vietnamplus.vn": "Vietnam Plus", "vietnamnet.vn": "Vietnamnet", "baochinhphu.vn": "Báo Chính phủ",
         "tuyensinhso.vn": "Tuyển sinh số"}
SCORE = re.compile(r"(\b(?:thắng|thua|hòa|hoà|tỉ số|tỷ số|dẫn|cầm hòa|cầm hoà)\b(?:\s+[^\s.,;:!?]+){0,5}?\s+)(\d)\s*[-–]\s*(\d)(?![\d/-])", re.I)


def readable(text: str) -> str:
    """ "thua Arsenal 2-3" is "hai ba", not the range "hai đến ba"; a newspaper's address is read as its name."""
    text = SCORE.sub(lambda m: f"{m[1]}{DIGITS[int(m[2])]} {DIGITS[int(m[3])]}", text)
    return re.sub(r"\b(?:www\.)?((?:[a-z0-9-]+\.)+(?:vn|net))\b", lambda m: SITES.get(m[1].lower(), m[0]), text, flags=re.I)


def wav(samples: np.ndarray) -> bytes:
    file = io.BytesIO()
    with wave.open(file, "wb") as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(RATE)
        out.writeframes((np.clip(samples, -1, 1) * 32767).astype("<i2").tobytes())
    return file.getvalue()


def pieces(stream: Iterable[np.ndarray]) -> Iterator[np.ndarray]:
    """Cut the sound where the voice pauses, so that it can start to play long before the sentence is finished."""
    held = np.zeros(0, np.float32)
    window = RATE // 25
    for chunk in stream:
        held = np.concatenate([held, np.asarray(chunk, np.float32).reshape(-1)])
        for end in range(len(held), int(SHORTEST * RATE) + window, -window):
            if np.abs(held[end - window:end]).max() < QUIET:
                yield held[:end - window // 2]
                held = held[end - window // 2:]
                break
    if len(held):
        yield held


class Speaker:
    def __init__(self):
        from vieneu import Vieneu

        self.engine = Vieneu(backend="onnx", precision=os.environ.get("LIFEMATE_TTS") or "int8")
        self.voices = [{"id": voice_id, "label": label} for label, voice_id in self.engine.list_preset_voices()]
        if not self.voices:
            raise RuntimeError("VieNeu-TTS has no preset voices")
        for _ in self("Xin chào."):  # the first sentence after loading is slow
            pass

    def __call__(self, text: str, voice: str | None = None) -> Iterator[bytes]:
        """-> WAV files to play one after the other. An unknown voice name falls back to the first preset."""
        known = {v["id"] for v in self.voices}
        stream = self.engine.infer_stream(readable(text[:MAX_CHARS]), voice=voice if voice in known else self.voices[0]["id"])
        return map(wav, pieces(stream))
