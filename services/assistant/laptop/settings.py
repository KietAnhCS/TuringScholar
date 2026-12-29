"""Laptop profile (RTX 4060 8 GB, 16 GB RAM): same architecture as the release, smaller models.

Import this first: it sets the environment the original modules read.
"""
from __future__ import annotations

import hashlib
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

WEIGHTS = ROOT / "weights"
OUT = Path(os.environ.get("LIFEMATE_OUT") or ROOT / "outputs" / "laptop")
DATA = ROOT / "data" / "train+public_test"

MODELS = {"2b": ("Qwen/Qwen3.5-2B", "15852e8c16360a2fea060d615a32b45270f8a8fc"),
          "4b": ("unsloth/Qwen3.5-4B", "3764fa359b9082ea5a1e4a5e3ac3aaf6e9671636")}  # the release's base
MODEL, REVISION = MODELS[os.environ.get("LIFEMATE_MODEL") or "2b"]
WHISPER = "openai/whisper-small"               # release: whisper-large-v3-turbo
WHISPER_DIR = Path(os.environ.get("ASR_WHISPER_DIR") or WEIGHTS / "whisper-small")
GIP_DIR = WEIGHTS / "gipformer_v3_a7"          # unchanged, CPU
MAX_LEN = int(os.environ.get("LIFEMATE_MAX_LEN") or 12288)   # release: 16384

os.environ.setdefault("DATA_ROOT", str(DATA))
os.environ.setdefault("ASR_GIP_DIR", str(GIP_DIR))
os.environ.setdefault("ASR_WHISPER_DIR", str(WHISPER_DIR))
os.environ.setdefault("ASR_SPEECH_FORMAT", "agree_or_dual_v1")
os.environ.setdefault("V9_PRESET", "aod2")
os.environ.setdefault("V9_RULES", "v2us_en2_aod2")
os.environ.setdefault("PYTORCH_CUDA_ALLOC_CONF", "expandable_segments:True")


def is_dev(sample_id: str) -> bool:
    """Fixed 10% hold-out, the same on every machine."""
    return int(hashlib.sha256(sample_id.encode()).hexdigest(), 16) % 10 == 0


def compute_dtype():
    """bfloat16 where the GPU has it; a Colab T4 does not, so float16 there."""
    import torch

    return torch.bfloat16 if torch.cuda.get_device_capability()[0] >= 8 else torch.float16  # 8 = Ampere


# Hard ceiling for this process on the GPU. Past it PyTorch raises instead of spilling into RAM and the page file.
VRAM_LIMIT_GB = float(os.environ.get("LIFEMATE_VRAM_GB") or 7.0)


def limit_vram() -> None:
    import torch

    total = torch.cuda.get_device_properties(0).total_memory / 2**30
    torch.cuda.set_per_process_memory_fraction(min(1.0, VRAM_LIMIT_GB / total))


def load_model(adapter: str | None = None):
    """Qwen3.5-2B in 4-bit, optionally with a trained LoRA adapter."""
    import torch
    from transformers import AutoModelForImageTextToText, AutoTokenizer, BitsAndBytesConfig

    dtype = compute_dtype()
    small = WEIGHTS / f"{MODEL.split('/')[-1]}-{REVISION[:8]}-nf4-{str(dtype).split('.')[-1]}"
    quant = BitsAndBytesConfig(
        load_in_4bit=True, bnb_4bit_quant_type="nf4", bnb_4bit_use_double_quant=True,
        bnb_4bit_compute_dtype=dtype, llm_int8_skip_modules=["visual", "lm_head"])
    tokenizer = AutoTokenizer.from_pretrained(MODEL, revision=REVISION)
    if (small / "config.json").exists():
        model = AutoModelForImageTextToText.from_pretrained(small, dtype=dtype, device_map={"": 0})
    else:
        model = AutoModelForImageTextToText.from_pretrained(
            MODEL, revision=REVISION, quantization_config=quant, dtype=dtype, device_map={"": 0})
        # Reading the full weights makes Windows grow its page file by over 10 GB, so do it only once.
        partial = small.with_name(small.name + ".partial")
        model.save_pretrained(partial)
        partial.rename(small)
    if adapter:
        from peft import PeftModel
        model = PeftModel.from_pretrained(model, adapter, autocast_adapter_dtype=False)  # keep bf16: half the VRAM
    return model, tokenizer
