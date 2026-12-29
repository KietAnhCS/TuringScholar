"""Qwen3.5-4B + the team's LoRA served by llama.cpp: same model, several times faster than transformers on Windows.

Two slots keep two prompts warm: slot 0 chooses tools (LoRA on), slot 1 writes answers (LoRA off).
"""
from __future__ import annotations

import json
import os
import secrets
import subprocess
import time
import urllib.error
import urllib.request
from collections.abc import Iterator

from fetch_llama import GGUF_FILE, LLAMA, LORA, SERVER
from job import die_with_parent

from modules.llm.chat import ChatTemplate

PORT = 8092
CONTEXT = 6144  # tokens per slot


def installed() -> bool:
    return all(p.exists() for p in (SERVER, LLAMA / GGUF_FILE, LORA))


class LlamaBackend(ChatTemplate):
    repetition_penalty = 1.0
    fast = True

    def __init__(self, adapter: bool = True):
        from transformers import AutoTokenizer
        from settings import MODELS

        repo, revision = MODELS["4b"]
        self.tok = AutoTokenizer.from_pretrained(repo, revision=revision)
        self.lora_scale = 1.0 if adapter else 0.0
        self.key = secrets.token_hex(16)  # web pages can reach local ports; only this process may use this one
        command = [str(SERVER), "-m", str(LLAMA / GGUF_FILE), "--lora", str(LORA), "--lora-init-without-apply",
                   "--host", "127.0.0.1", "--port", str(PORT), "-ngl", "99", "-c", str(2 * CONTEXT), "-np", "2",
                   # By default old prompts are kept in up to 8 GB of RAM, which fills a 16 GB laptop and then drive C.
                   "--cache-ram", "0", "--ctx-checkpoints", "4",
                   # Smaller work buffers, and the graphics memory is given back after ten quiet minutes.
                   "-ub", "256", "--sleep-idle-seconds", "600",
                   "--no-webui", "--special"]
        with open(LLAMA / "server.log", "w", encoding="utf-8") as log:
            self.process = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT, cwd=LLAMA,
                                            env={**os.environ, "LLAMA_API_KEY": self.key},
                                            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        die_with_parent(self.process)
        for _ in range(240):
            if self.process.poll() is not None:
                raise RuntimeError(f"llama-server stopped, see {LLAMA / 'server.log'}")
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{PORT}/health", timeout=2).close()
                return
            except (urllib.error.URLError, OSError):
                time.sleep(0.5)
        raise RuntimeError("llama-server did not become ready")

    def stream(self, prompt: str, max_tokens: int, adapter: bool = True, special: bool = False,
               stop: list[str] | None = None) -> Iterator[str]:
        """The answer piece by piece. Closing the generator closes the request, which stops the model."""
        body = {"prompt": prompt, "n_predict": max_tokens, "temperature": 0, "repeat_penalty": self.repetition_penalty,
                "stream": True, "cache_prompt": True, "id_slot": 0 if adapter else 1,
                "stop": [*(stop or []), "<|im_end|>", "<|endoftext|>"],
                "lora": [{"id": 0, "scale": self.lora_scale if adapter else 0.0}]}
        request = urllib.request.Request(f"http://127.0.0.1:{PORT}/completion", json.dumps(body).encode(),
                                         {"Content-Type": "application/json", "Authorization": f"Bearer {self.key}"})
        try:
            response = urllib.request.urlopen(request, timeout=120)
        except urllib.error.HTTPError as exc:
            raise RuntimeError(f"llama-server: {exc.read()[:300]!r}") from exc
        with response:
            for line in response:
                if line.startswith(b"data: ") and line[6:7] == b"{":
                    event = json.loads(line[6:])
                    if event.get("content"):
                        yield event["content"]
                    if event.get("stop"):
                        return

    def _one_stop(self, prompt: str, max_tokens: int, stop: list[str] | None = None) -> tuple[str, str]:
        return "".join(self.stream(prompt, max_tokens, stop=stop)), "stop"

    def generate_capped(self, prompts: list[str], max_tokens: int) -> list[str]:
        return [self._one_stop(p, max_tokens)[0] for p in prompts]
