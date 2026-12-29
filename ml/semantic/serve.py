"""Embeds live queries for the Rust backend.

    python ml/semantic/serve.py          # http://127.0.0.1:8091

POST /embed {"text": "..."} -> {"model": "...", "vector": [...]}. When this is not running the
backend answers with keyword search alone.

Runs on the CPU through llama.cpp (about 0.7 GB of RAM) once `services/assistant/laptop/fetch_llama.py` has
downloaded the compressed model, otherwise through PyTorch (about 2 GB).
"""

import json
import os
import secrets
import subprocess
import sys
import time
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

PORT = int(os.environ.get("SEMANTIC_PORT", "8091"))
KEY = os.environ.get("SEMANTIC_MODEL", "bge-m3")
MAX_BODY = 8_192

ASSISTANT = Path(__file__).resolve().parents[2] / "services" / "assistant"
LLAMA = ASSISTANT / "weights" / "llama"
GGUF = LLAMA / "bge-m3-Q8_0.gguf"
SERVER = LLAMA / "bin" / ("llama-server.exe" if sys.platform == "win32" else "llama-server")


class LlamaEncoder:
    """bge-m3 in llama.cpp, in a child process that ends with this one."""

    name, port = "BAAI/bge-m3", 8093

    def __init__(self):
        sys.path.insert(0, str(ASSISTANT / "laptop"))
        from job import die_with_parent

        self.key = secrets.token_hex(16)  # web pages can reach local ports; only this process may use this one
        command = [str(SERVER), "-m", str(GGUF), "--embedding", "--pooling", "cls", "--device", "none", "-t", "4",
                   "-c", "512", "-b", "512", "-ub", "512", "-np", "1", "--cache-ram", "0",
                   "--host", "127.0.0.1", "--port", str(self.port), "--no-webui"]
        with open(LLAMA / "meaning.log", "w", encoding="utf-8") as log:
            process = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT, cwd=LLAMA,
                                       env={**os.environ, "LLAMA_API_KEY": self.key},
                                       creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        die_with_parent(process)
        for _ in range(120):
            if process.poll() is not None:
                raise RuntimeError(f"llama-server stopped, see {LLAMA / 'meaning.log'}")
            try:
                return urllib.request.urlopen(f"http://127.0.0.1:{self.port}/health", timeout=2).close()
            except OSError:
                time.sleep(0.5)
        raise RuntimeError("llama-server did not become ready")

    def __call__(self, text: str) -> list[float]:
        # Long texts would not fit in the 512 tokens the articles were cut to as well.
        request = urllib.request.Request(f"http://127.0.0.1:{self.port}/v1/embeddings", json.dumps({"input": text[:1000]}).encode(),
                                         {"Content-Type": "application/json", "Authorization": f"Bearer {self.key}"})
        with urllib.request.urlopen(request, timeout=10) as response:
            return json.load(response)["data"][0]["embedding"]


class TorchEncoder:
    def __init__(self):
        from embed import MODELS, Encoder

        self.name = MODELS[KEY]["name"]
        # One query is short: the CPU is fast enough and the GPU stays free for the voice assistant.
        self.encoder = Encoder(KEY, device=os.environ.get("SEMANTIC_DEVICE", "cpu"))

    def __call__(self, text: str) -> list[float]:
        return [float(x) for x in self.encoder.encode([text], "query")[0]]


encoder = LlamaEncoder() if KEY == "bge-m3" and GGUF.exists() and SERVER.exists() else TorchEncoder()


class Handler(BaseHTTPRequestHandler):
    def reply(self, status: int, body: dict) -> None:
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self) -> None:
        self.reply(200, {"model": encoder.name}) if self.path == "/health" else self.reply(404, {})

    def do_POST(self) -> None:
        size = int(self.headers.get("Content-Length") or 0)
        if self.path != "/embed" or not 0 < size <= MAX_BODY:
            return self.reply(400, {"error": "POST /embed with a short JSON body"})
        try:
            text = json.loads(self.rfile.read(size))["text"].strip()
        except (ValueError, KeyError, AttributeError, TypeError):
            return self.reply(400, {"error": "expected {\"text\": \"...\"}"})
        try:
            vector = encoder(text)
        except OSError as exc:
            return self.reply(503, {"error": str(exc)})
        self.reply(200, {"model": encoder.name, "vector": vector})

    def log_message(self, *_) -> None:
        pass


if __name__ == "__main__":
    encoder("khởi động")
    print(f"embedding {encoder.name} on http://127.0.0.1:{PORT}", flush=True)
    ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
