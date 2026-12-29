"""Download the assistant's models (about 12 GB) and whisper-small, used to transcribe training data. No competition data is downloaded."""
from __future__ import annotations

import json

from settings import GIP_DIR, MODELS, ROOT, WEIGHTS, WHISPER, WHISPER_DIR

from huggingface_hub import snapshot_download

from scripts import merge_t3m
from scripts.fetch_weights import install_asr

spec = json.loads((ROOT / "scripts" / "asr_weights.json").read_text())
for name in spec:
    install_asr(WEIGHTS, name, spec[name])
snapshot_download(WHISPER, local_dir=WHISPER_DIR, allow_patterns=["*.json", "*.txt", "model.safetensors"])
merge_t3m.snapshot(merge_t3m.BASE_REPO, merge_t3m.BASE_REVISION, merge_t3m.BASE_SHA256)
merge_t3m.snapshot(merge_t3m.ADAPTER_REPO, merge_t3m.ADAPTER_REVISION, merge_t3m.ADAPTER_SHA256)
repo, revision = MODELS["2b"]  # the fallback
snapshot_download(repo, revision=revision)
print("All models are ready.")
