"""Download only what the running assistant needs (about 7 GB), for the Docker image. Finished files are kept."""
from __future__ import annotations

import json

from settings import MODELS, ROOT, WEIGHTS

import fetch_llama
from scripts.fetch_weights import install_asr


def main() -> None:
    from transformers import AutoTokenizer

    for name, spec in json.loads((ROOT / "scripts" / "asr_weights.json").read_text()).items():
        install_asr(WEIGHTS, name, spec)
    fetch_llama.main()
    repo, revision = MODELS["4b"]
    AutoTokenizer.from_pretrained(repo, revision=revision)


if __name__ == "__main__":
    main()
