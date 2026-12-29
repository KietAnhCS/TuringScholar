"""Download llama.cpp and the 6-bit GGUF of Qwen3.5-4B, and convert the team's LoRA for it. About 4.5 GB."""
from __future__ import annotations

import hashlib
import shutil
import subprocess
import sys
import tarfile
import urllib.request
import zipfile
from pathlib import Path

from settings import WEIGHTS
from scripts import merge_t3m as M

LLAMA = WEIGHTS / "llama"
TAG = "b13710"
RELEASE = f"https://github.com/ggml-org/llama.cpp/releases/download/{TAG}/"
WINDOWS = {  # CUDA 12.4 works with every NVIDIA driver from 551 on
    f"llama-{TAG}-bin-win-cuda-12.4-x64.zip": "97bdaa66c17187efb644b7b517676edbca0a5f364fa2e70edc69fe622f33b727",
    "cudart-llama-bin-win-cuda-12.4-x64.zip": "8c79a9b226de4b3cacfd1f83d24f962d0773be79f1e7b75c6af4ded7e32ae1d6",
}
LINUX = {
    f"llama-{TAG}-bin-ubuntu-cuda-12.8-x64.tar.gz": "9a5cfdffc0db01695cebe2f8ee542669d8c8c75b01cdebcfb7ecf897e942d02e",
    f"cudart-llama-{TAG}-bin-ubuntu-cuda-12.8-x64.tar.gz": "a2ad746f9e1b88e04dd6475ec2ef0d6c4e1081f050da7c9b47810caaa1469dda",
}
ARCHIVES = WINDOWS if sys.platform == "win32" else LINUX
SERVER = LLAMA / "bin" / ("llama-server.exe" if sys.platform == "win32" else "llama-server")
GGUF_REPO, GGUF_REVISION, GGUF_FILE = "unsloth/Qwen3.5-4B-GGUF", "e87f176479d0855a907a41277aca2f8ee7a09523", "Qwen3.5-4B-Q6_K.gguf"
# Finds articles by meaning (ml/semantic/serve.py). Same model as the stored vectors, compressed to 8 bits.
MEANING_REPO, MEANING_REVISION, MEANING_FILE = "gpustack/bge-m3-GGUF", "2d48f1737679ad900d5c26c5aad5410e9c70fdca", "bge-m3-Q8_0.gguf"
LORA = LLAMA / "t3m-lora-f16.gguf"


def download(url: str, path: Path, sha256: str | None = None) -> None:
    with urllib.request.urlopen(url) as response, path.open("wb") as out:
        shutil.copyfileobj(response, out, 1 << 20)
    if sha256 and hashlib.sha256(path.read_bytes()).hexdigest() != sha256:
        path.unlink()
        raise SystemExit(f"{path.name}: checksum mismatch")


def unpack(archive: Path, folder: Path) -> None:
    """The files of the archive directly in `folder`: on Linux they come in a folder of their own."""
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as z:
            return z.extractall(folder)
    with tarfile.open(archive) as t:
        for member in t.getmembers():
            if not member.isdir():
                member.name = Path(member.name).name
                t.extract(member, folder, filter="data")


def main() -> None:
    LLAMA.mkdir(parents=True, exist_ok=True)
    binaries = LLAMA / "bin"
    if not SERVER.exists():
        for name, digest in ARCHIVES.items():
            archive = LLAMA / name
            download(RELEASE + name, archive, digest)
            unpack(archive, binaries)
            archive.unlink()
            print("ready", name, flush=True)
    for repo, revision, name in ((GGUF_REPO, GGUF_REVISION, GGUF_FILE), (MEANING_REPO, MEANING_REVISION, MEANING_FILE)):
        if not (LLAMA / name).exists():
            from huggingface_hub import hf_hub_download

            hf_hub_download(repo, name, revision=revision, local_dir=LLAMA)
            print("ready", name, flush=True)
    if not LORA.exists():
        source = LLAMA / f"llama.cpp-{TAG}"
        if not source.exists():
            archive = LLAMA / "source.zip"
            download(f"https://github.com/ggml-org/llama.cpp/archive/refs/tags/{TAG}.zip", archive)
            with zipfile.ZipFile(archive) as z:
                z.extractall(LLAMA, [n for n in z.namelist() if n.split("/")[1] in ("gguf-py", "conversion") or n.endswith(".py") and n.count("/") == 1])
            archive.unlink()
        adapter = M.snapshot(M.ADAPTER_REPO, M.ADAPTER_REVISION, M.ADAPTER_SHA256)
        M.verify_files(adapter, M.ADAPTER_SHA256)
        # Only the configuration is needed. A folder of its own, because an index naming absent weights is an error.
        small = [n for n in M.BASE_SHA256 if not n.startswith("model.safetensors")]
        cached = M.snapshot(M.BASE_REPO, M.BASE_REVISION, small)
        base = source / "base"
        base.mkdir(exist_ok=True)
        for name in small:
            shutil.copyfile(cached / name, base / name)
        subprocess.run([sys.executable, str(source / "convert_lora_to_gguf.py"), str(adapter), "--base", str(base),
                        "--outtype", "f16", "--outfile", str(LORA)], check=True)
        shutil.rmtree(source)
        print("ready", LORA.name, flush=True)


if __name__ == "__main__":
    main()
