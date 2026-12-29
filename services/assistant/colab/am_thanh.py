"""Đọc các câu mẫu thành tiếng (VieNeu-TTS), thêm tiếng ồn, rồi cho hai mô hình nghe của app nghe lại.

    python colab/am_thanh.py         làm những mẫu chưa có hoặc đã đổi câu; bị ngắt thì chạy lại, nó làm tiếp.
                                     Chạy trước du_lieu.py nhap / chia

Kết quả: Datafinetuning/browser/am_thanh/<id>/*.wav và nghe.json. Đây là giọng máy, sạch hơn người nói thật.
"""
from __future__ import annotations

import hashlib
import io
import json
import shutil
import tempfile
from pathlib import Path

import du_lieu as D
from settings import GIP_DIR, limit_vram

VOICE = D.DATA / "am_thanh"
RATE = 16_000
# How a recording is spoiled, and how often. The noise is made here; only the speaker is a synthetic voice.
NOISES = {"clean": 0.35, "babble": 0.20, "fan": 0.15, "street": 0.12, "far": 0.12, "cut": 0.06}


def said(row: dict) -> dict[str, str]:
    """file -> words: the turns before are <id>_u1.wav, _u2.wav …, the request itself <id>.wav"""
    before = [m["content"] for m in D.talk(row["previous_turns"]) if m["role"] == "user"]
    return {**{f"{row['id']}_u{n}.wav": text for n, text in enumerate(before, 1)}, f"{row['id']}.wav": row["spoken_text"]}


def coloured(n: int, power: float, rng):
    """Noise that is stronger at low frequencies: 1 like a street, 2 like a fan."""
    import numpy as np

    spectrum = np.fft.rfft(rng.standard_normal(n))
    f = np.fft.rfftfreq(n, 1 / RATE)
    return np.fft.irfft(spectrum / np.maximum(f, 40) ** (power / 2), n)


def spoil(sound, kind: str, snr: float, rng, others: list):
    """The recording as a laptop would hear it: people talking behind, a fan, traffic, far from the microphone,
    or with the first word cut off. `snr` in dB: how much louder the speaker is than the noise."""
    import numpy as np

    n = len(sound)
    if kind == "clean":
        return sound
    if kind == "cut":  # pressed the button a little late
        return sound[int((np.abs(sound) > 0.02).argmax() + 0.12 * RATE):]
    if kind == "far":  # echoes of a room
        t = np.arange(int(0.35 * RATE)) / RATE
        room = rng.standard_normal(len(t)) * np.exp(-t / 0.07) * 0.06
        room[0] = 1
        sound, noise = np.convolve(sound, room)[:n], coloured(n, 1, rng)
    elif kind == "babble" and others:
        noise = sum(np.resize(others[i], n) for i in rng.choice(len(others), min(3, len(others)), replace=False))
    elif kind == "street":
        noise = coloured(n, 1, rng) * (1 + 0.8 * np.sin(2 * np.pi * 0.4 * np.arange(n) / RATE + rng.uniform(0, 6)))
    else:
        noise = coloured(n, 2, rng)
    loud = np.sqrt(np.mean(sound ** 2) / (np.mean(noise ** 2) + 1e-12)) * 10 ** (-snr / 20)
    mixed = sound + loud * noise
    return mixed / max(1.0, np.abs(mixed).max() / 0.95)


def main() -> None:
    import numpy as np
    import soundfile
    from scipy.signal import resample_poly

    rows = D.read("can_duyet") + D.read("da_duyet")
    path = VOICE / "nghe.json"
    done = json.loads(path.read_text("utf-8")) if path.exists() else {}
    def save() -> None:
        path.write_text(json.dumps(done, ensure_ascii=False, indent=1), "utf-8", newline="\n")

    todo = [r for r in rows if done.get(r["id"], {}).get("said") != said(r) or "noise" not in done[r["id"]]]
    if todo:
        from tts import Speaker

        speaker, others = Speaker(), []
        voices = [v["id"] for v in speaker.voices]
        for count, row in enumerate(todo, 1):
            folder = VOICE / row["id"]
            if folder.exists():
                shutil.rmtree(folder)
            folder.mkdir(parents=True)
            seed = int(hashlib.sha256(row["id"].encode()).hexdigest(), 16)
            rng, voice = np.random.default_rng(seed % 2**32), voices[seed % len(voices)]
            kind, snr = str(rng.choice(list(NOISES), p=list(NOISES.values()))), int(rng.integers(5, 21))
            for name, text in said(row).items():
                sound = np.concatenate([soundfile.read(io.BytesIO(piece))[0] for piece in speaker(text, voice)])
                sound = resample_poly(sound, RATE, 48_000)
                soundfile.write(folder / name, spoil(sound, kind, snr, rng, others), RATE, subtype="PCM_16")
                others = [*others[-20:], sound]
            done[row["id"]] = {"said": said(row), "voice": voice, "noise": kind if kind in ("clean", "cut") else f"{kind} {snr} dB"}
            if count % 25 == 0 or count == len(todo):
                save()
                print(f"đã đọc {count}/{len(todo)}", flush=True)
        del speaker

    todo = [r for r in rows if "user_speech" not in done[r["id"]]]
    if not todo:
        return print("không có câu nào mới")
    limit_vram()
    from search_server import ASSISTANT_WHISPER
    from modules.asr.pipeline import ASRPipeline

    listen = ASRPipeline(GIP_DIR, ASSISTANT_WHISPER, speech_format="agree_or_dual_v1")  # as in search_server.Speech
    with tempfile.TemporaryDirectory() as folder:
        for count, row in enumerate(todo, 1):
            shutil.copy(VOICE / row["id"] / f"{row['id']}.wav", Path(folder, "turn.wav"))
            try:
                heard = listen.transcribe({"id": "chat", "audio": "turn.wav", "context": {}}, folder)[-1]
                result = {"agreed": heard["agreed"], "gipformer": heard["text"], "whisper": heard["hypotheses"]["alt_whisper"], "user_speech": heard["user_speech"]}
            except ValueError as exc:  # nothing that could be put side by side: such a sample is learned as typed
                print(f"{row['id']} không nghe được: {exc}", flush=True)
                result = {"agreed": False, "gipformer": "", "whisper": "", "user_speech": ""}
            done[row["id"]] |= result
            if count % 25 == 0 or count == len(todo):
                save()
                print(f"đã nghe {count}/{len(todo)}", flush=True)


if __name__ == "__main__":
    main()
