"""QLoRA: dạy Qwen3.5-4B chọn công cụ cho trình duyệt. Chạy trên Colab T4 (hoặc GPU 8 GB trở lên).

    python train_lora.py                 so vài cấu hình, giữ cấu hình tốt nhất trên dev, chấm test một lần
    python train_lora.py --trial         vài bước để thử máy, không lấy kết quả

--data là thư mục Datafinetuning/browser (python colab/du_lieu.py chia), hoặc thư mục chứa thẳng train.jsonl, dev.jsonl,
test.jsonl và train_tools_catalog.json như trên Colab. Kết quả nằm trong --out.
"""
from __future__ import annotations

import argparse
import datetime
import gc
import hashlib
import json
import math
import random
import re
import time
import threading
import unicodedata
from collections import Counter
from pathlib import Path

import torch
import torch.nn.functional as F

MODEL, REVISION = "unsloth/Qwen3.5-4B", "3764fa359b9082ea5a1e4a5e3ac3aaf6e9671636"  # the one the app runs
LAYERS = r".*language_model.*\.(q_proj|k_proj|v_proj|o_proj|up_proj|down_proj|gate_proj)"
CONFIGS = [{"r": 8, "lr": 1e-4}, {"r": 16, "lr": 1e-4}, {"r": 16, "lr": 2e-4}]
EPOCHS, BATCH, SEED = 5, 4, 3407
DTYPE = torch.bfloat16  # a T4 only emulates it, but in float16 every gradient of this model came out as nan there


class Progress:
    """One line now and then: how much of the whole run is done, and how long the rest takes at the pace so far."""

    def __init__(self) -> None:
        self.total, self.done, self.start, self.last = 0, 0.0, time.time(), 0.0

    def plan(self, total: float) -> None:
        self.total, self.done, self.start = total, 0.0, time.time()

    def add(self, amount: float, text: str) -> None:
        self.done += amount
        if self.total and time.time() - self.last >= 15:
            self.last, spent = time.time(), time.time() - self.start
            left = spent * max(0.0, self.total / self.done - 1)
            print(f"TIẾN TRÌNH {min(99.9, 100 * self.done / self.total):.1f}% | {text} | đã chạy {spent / 60:.0f} phút, còn khoảng {left / 60:.0f} phút", flush=True)


PROGRESS = Progress()
ANSWER, LEARN, LOOK = 1.0, 1.0, 0.3  # rough cost of one sample: answered, learned from, only its loss


def watch_download(stop: threading.Event) -> None:
    from huggingface_hub.constants import HF_HUB_CACHE

    folder = Path(HF_HUB_CACHE)
    while not stop.wait(15):
        size = 0
        for f in folder.rglob("*"):
            try:
                size += 0 if f.is_symlink() or not f.is_file() else f.stat().st_size
            except OSError:  # renamed when its download ended
                pass
        print(f"đang tải và nạp mô hình: đã có {size / 1e9:.1f} GB trên máy", flush=True)


def load(ready: str | None):
    from transformers import AutoModelForImageTextToText, AutoTokenizer, BitsAndBytesConfig

    quant = BitsAndBytesConfig(load_in_4bit=True, bnb_4bit_quant_type="nf4", bnb_4bit_use_double_quant=True,
                               bnb_4bit_compute_dtype=DTYPE, llm_int8_skip_modules=["visual", "lm_head"])
    tokenizer = AutoTokenizer.from_pretrained(MODEL, revision=REVISION)
    if ready:  # already in 4 bits on this disk
        model = AutoModelForImageTextToText.from_pretrained(ready, dtype=DTYPE, device_map={"": 0})
    else:
        model = AutoModelForImageTextToText.from_pretrained(MODEL, revision=REVISION, quantization_config=quant, dtype=DTYPE, device_map={"": 0})
    for p in model.parameters():
        p.requires_grad_(False)
    return model, tokenizer


def read(folder: Path, trial: bool) -> dict[str, list[dict]]:
    """The samples as chats: what the running assistant would send to the model, and the calls to learn."""
    def find(split: str, name: str) -> str:
        path = folder / split / name
        return (path if path.exists() else folder / name).read_text("utf-8")

    book = json.loads(find("train", "train_tools_catalog.json"))
    tools = [{"type": "function", "function": {k: t[k] for k in ("name", "description", "parameters")}} for app in book["apps"] for t in app["tools"]]
    parts = {}
    for split in ("train", "dev", "test"):
        parts[split] = []
        for line in find(split, f"{split}.jsonl").splitlines():
            row = json.loads(line)
            if not row["reviewed"] and not trial:
                raise SystemExit("Dữ liệu này là bản nháp chưa duyệt. Duyệt mẫu rồi chạy: python colab/du_lieu.py chia")
            page, now = row["context"]["open_page"], datetime.datetime.fromisoformat(row["context"]["current_time"])
            where = f"Trang đang mở: {page['title'][:150]} ({page['url'][:150]})" if page else book["no_open_page"]
            said = row["asr"]["user_speech"] if row["input"] == "speech" else row["audio_text"]
            parts[split].append({"id": row["id"], "nhom": row["group"], "tools": tools, "calls": row["label"]["tool_calls"], "messages": [
                {"role": "system", "content": f"{book['system_prompt']}\nHôm nay là ngày {now:%d/%m/%Y}.\n{where}"},
                *({"role": m["role"], "content": m.get("audio_text") or m["text"]} for m in row["history"]), {"role": "user", "content": said}]})
    return parts


def wanted(calls: list[dict]) -> str:
    """The calls as the model writes them, which is also what the app reads."""
    text = []
    for call in calls:
        args = "".join(f"<parameter={k}>\n{v}\n</parameter>\n" for k, v in call["arguments"].items())
        text.append(f"<tool_call>\n<function={call['name']}>\n{args}</function>\n</tool_call>")
    return "\n".join(text) + "<|im_end|>"


def encode(row: dict, tokenizer) -> tuple[list[int], list[int]]:
    prompt = tokenizer.apply_chat_template(row["messages"], tools=row["tools"], add_generation_prompt=True, enable_thinking=False, tokenize=False)
    return (tokenizer(prompt, add_special_tokens=False)["input_ids"], tokenizer(wanted(row["calls"]), add_special_tokens=False)["input_ids"])


def loss_of(model, pair) -> torch.Tensor:
    """Cross-entropy on the answer only; the prompt is given, not learned."""
    prompt, answer = pair
    ids = torch.tensor([prompt + answer], device="cuda")
    base = model.get_base_model()
    with torch.autocast("cuda", dtype=DTYPE):
        hidden = base.model(input_ids=ids, use_cache=False).last_hidden_state[0, len(prompt) - 1:-1]
        logits = base.lm_head(hidden)
    return F.cross_entropy(logits.float(), ids[0, len(prompt):])


@torch.no_grad()
def mean_loss(model, pairs) -> float:
    model.eval()
    total = 0.0
    for n, pair in enumerate(pairs, 1):
        total += loss_of(model, pair).item()
        PROGRESS.add(LOOK, f"đo loss dev {n}/{len(pairs)}")
    return total / len(pairs)


def parse(text: str) -> list[dict]:
    calls = []
    for name, inner in re.findall(r"<function=([^>\s]+)>\s*(.*?)\s*</function>", text, re.S):
        calls.append({"name": name, "arguments": dict(re.findall(r"<parameter=([^>\s]+)>\n?(.*?)\n?</parameter>", inner, re.S))})
    return calls


def words(text) -> set[str]:
    return set(re.findall(r"\w+", unicodedata.normalize("NFC", str(text)).lower()))


FUZZY = {"query", "name", "text", "question"}  # free text, compared by its words


def token_f1(a, b) -> float:
    a, b = (re.findall(r"\w+", unicodedata.normalize("NFC", str(t)).lower()) for t in (a, b))
    same = sum((Counter(a) & Counter(b)).values())
    return 2 * same / (len(a) + len(b)) if same else 0.0


def allowed(call: dict, tools: list[dict]) -> bool:
    """Does the call fit the schema? One that does not is refused: it counts as wrong and changes nothing."""
    known = next((t["function"]["parameters"]["properties"] for t in tools if t["function"]["name"] == call["name"]), None)
    return known is not None and set(call["arguments"]) == set(known) and all(
        ("enum" not in known[k] or v in known[k]["enum"]) and (known[k]["type"] != "integer" or str(v).strip().isdigit()) for k, v in call["arguments"].items())


def state_hash(calls: list[dict]) -> str:
    """What the browser went through: every command that changes it, in order, without the free text."""
    steps = [[c["name"], {k: str(v).strip() for k, v in sorted(c["arguments"].items()) if k not in FUZZY}] for c in calls if c["name"] not in ("web_search", "read_page")]
    return hashlib.sha256(json.dumps(steps, ensure_ascii=False).encode()).hexdigest()


def zac_score(got: list[dict], want: list[dict], tools: list[dict]) -> float:
    """The score of ZAC 2026 LifeMate for one sample, 0 to 1: 0 unless the final state is right, else the F1 of the calls.

    Two things are ours. zaic_tools does not know a browser, so state_hash() stands in for its hash. And
    answer_directly means "no tool", the empty list of the contest. As in the app, <function=close_tab> is
    browser_control, and the user's own sentence replaces the question of read_page, so that field always fits."""
    controls = next((t["function"]["parameters"]["properties"]["action"]["enum"] for t in tools if t["function"]["name"] == "browser_control"), ())
    got = [{"name": "browser_control", "arguments": {"action": c["name"]}} if c["name"] in controls else c for c in got if c["name"] != "answer_directly"]
    want = [c for c in want if c["name"] != "answer_directly"]
    if not want:
        return float(not got)
    if state_hash([c for c in got if allowed(c, tools)]) != state_hash(want):
        return 0.0
    left, matched = list(want), 0
    for call in got:
        for gold in left if allowed(call, tools) else ():
            if call["name"] == gold["name"] and all(
                    k == "question" or (token_f1(call["arguments"][k], v) > 0.6 if k in FUZZY else str(call["arguments"][k]).strip() == str(v)) for k, v in gold["arguments"].items()):
                left.remove(gold)
                matched += 1
                break
    return 2 * matched / (len(got) + len(want))  # = 2PR / (P + R)


def right(got: list[dict], want: list[dict], tools_known: list[dict] = ()) -> tuple[bool, bool]:
    """-> (right tools in order, right arguments too). Free text counts when it has at least half of the wanted words;
    the question of read_page never counts, because the app uses the user's own sentence instead."""
    # The app also takes <function=close_tab> for browser_control with action close_tab.
    controls = next((t["function"]["parameters"]["properties"]["action"]["enum"] for t in tools_known if t["function"]["name"] == "browser_control"), ())
    got = [{"name": "browser_control", "arguments": {"action": c["name"]}} if c["name"] in controls else c for c in got]
    tools = [c["name"] for c in got] == [c["name"] for c in want]
    if not tools:
        return False, False
    for g, w in zip(got, want):
        for key, value in w["arguments"].items():
            have = g["arguments"].get(key, "")
            if key in ("query", "name", "text"):
                if 2 * len(words(have) & words(value)) < len(words(value)):
                    return True, False
            elif key != "question" and str(have).strip() != str(value):
                return True, False
    return True, True


@torch.no_grad()
def examine(model, tokenizer, rows, pairs) -> dict:
    model.eval()
    model.config.use_cache = True
    stop, results = tokenizer.convert_tokens_to_ids("<|im_end|>"), []
    for n, (row, (prompt, _)) in enumerate(zip(rows, pairs), 1):
        ids = torch.tensor([prompt], device="cuda")
        with torch.autocast("cuda", dtype=DTYPE):
            out = model.generate(input_ids=ids, attention_mask=torch.ones_like(ids), max_new_tokens=120, do_sample=False,
                                 eos_token_id=stop, pad_token_id=stop)
        text = tokenizer.decode(out[0, len(prompt):], skip_special_tokens=False).replace("<|im_end|>", "").strip()
        got = parse(text) or [{"name": "answer_directly", "arguments": {}}]  # no call: the app then answers in words
        tool, whole = right(got, row["calls"], row["tools"])
        results.append({"id": row["id"], "nhom": row["nhom"], "cau": row["messages"][-1]["content"], "can": row["calls"], "ra": got, "tool": tool, "dung": whole, "zac": zac_score(got, row["calls"], row["tools"]), "chu": text})
        PROGRESS.add(ANSWER, f"chấm điểm câu {n}/{len(rows)}")
    return {"zac": 100 * sum(r["zac"] for r in results) / len(results), "tool": sum(r["tool"] for r in results) / len(results), "all": sum(r["dung"] for r in results) / len(results), "rows": results}


def fit(base, config: dict, train, dev, epochs: int, steps: int, folder: Path):
    """-> (model with the best epoch's LoRA, its loss curve)"""
    from peft import LoraConfig, get_peft_model, get_peft_model_state_dict, set_peft_model_state_dict

    torch.manual_seed(SEED)
    model = get_peft_model(base, LoraConfig(r=config["r"], lora_alpha=config["r"], lora_dropout=0.05, target_modules=LAYERS))
    model.gradient_checkpointing_enable(gradient_checkpointing_kwargs={"use_reentrant": False})
    model.enable_input_require_grads()
    params = [p for p in model.parameters() if p.requires_grad]
    print(f"\n{config}: {sum(p.numel() for p in params):,} tham số học", flush=True)
    total = steps or math.ceil(len(train) / BATCH) * epochs
    opt = torch.optim.AdamW(params, lr=config["lr"], weight_decay=0.01)
    warm = max(1, total // 10)
    sched = torch.optim.lr_scheduler.LambdaLR(opt, lambda s: min(1, (s + 1) / warm) * 0.5 * (1 + math.cos(math.pi * min(1, s / total))))
    skipped = 0
    curve = [{"epoch": 0, "train": None, "dev": mean_loss(model, dev)}]
    print(f"  epoch 0: dev {curve[0]['dev']:.4f}", flush=True)
    best, kept, step, start = float("inf"), None, 0, time.time()
    for epoch in range(1, epochs + 1):
        model.train()
        order, losses = random.Random(SEED + epoch).sample(range(len(train)), len(train)), []
        for i in range(0, len(order), BATCH):
            batch = order[i:i + BATCH]
            for j in batch:
                loss = loss_of(model, train[j])
                (loss / len(batch)).backward()
                losses.append(loss.item())
            if math.isfinite(torch.nn.utils.clip_grad_norm_(params, 1.0).item()):
                opt.step()
                sched.step()
            else:
                skipped += 1
                if skipped >= 3 and skipped > step // 10:
                    raise SystemExit("gradient là nan: mô hình không học được gì, dừng lại")
            opt.zero_grad(set_to_none=True)
            step += 1
            PROGRESS.add(LEARN * len(batch), f"r={config['r']}, lr={config['lr']:g} | epoch {epoch}/{epochs} | bước {step}/{total} | loss {sum(losses[-20:]) / len(losses[-20:]):.3f}")
            if step == total:
                break
        if not all(map(math.isfinite, losses)):
            raise SystemExit("loss không còn là số hữu hạn: giảm lr rồi chạy lại")
        curve.append({"epoch": epoch, "train": sum(losses) / len(losses), "dev": mean_loss(model, dev)})
        print(f"  epoch {epoch}: train {curve[-1]['train']:.4f}, dev {curve[-1]['dev']:.4f}, {time.time() - start:.0f}s, "
              f"VRAM {torch.cuda.max_memory_allocated() / 2**30:.1f} GB, {skipped} bước bị bỏ", flush=True)
        if curve[-1]["dev"] < best:
            best, kept = curve[-1]["dev"], {k: v.detach().cpu().clone() for k, v in get_peft_model_state_dict(model).items()}
        if step == total:
            break
    set_peft_model_state_dict(model, kept)
    model.gradient_checkpointing_disable()
    model.save_pretrained(folder)
    return model, curve


def draw(runs: list[dict], path: Path) -> None:
    import matplotlib

    matplotlib.use("Agg")
    import matplotlib.pyplot as plt

    fig, axes = plt.subplots(1, len(runs), figsize=(4 * len(runs), 3.2), sharey=True, squeeze=False)
    for ax, run in zip(axes[0], runs):
        curve = run["curve"]
        ax.plot([e["epoch"] for e in curve[1:]], [e["train"] for e in curve[1:]], "o-", color="#257de0", lw=2, label="loss train")
        ax.plot([e["epoch"] for e in curve], [e["dev"] for e in curve], "o-", color="#f47230", lw=2, label="loss dev")
        ax.set_title(f"r = {run['config']['r']}, lr = {run['config']['lr']:g}", loc="left", fontsize=11)
        ax.set_xlabel("epoch")
        ax.grid(color="#e7e7e7", lw=0.7)
        ax.spines[["top", "right"]].set_visible(False)
    axes[0][0].set_ylabel("cross-entropy")
    axes[0][0].set_ylim(0, None)
    axes[0][0].legend(frameon=False)
    fig.tight_layout()
    fig.savefig(path, dpi=160)


def main() -> None:
    here = Path(__file__).resolve().parent
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--data", type=Path, default=here)
    ap.add_argument("--out", type=Path, default=here / "ket_qua")
    ap.add_argument("--ready", help="a folder that holds the model in 4 bits already")
    ap.add_argument("--trial", action="store_true")
    ap.add_argument("--epochs", type=int)
    ap.add_argument("--learn-only", action="store_true", help="stop before the answers are scored: that part can run on another machine")
    a = ap.parse_args()
    if not torch.cuda.is_available():
        raise SystemExit("Không thấy GPU. Trên Colab: Runtime > Change runtime type > T4 GPU.")

    rows = read(a.data, a.trial)
    stop = threading.Event()
    threading.Thread(target=watch_download, args=(stop,), daemon=True).start()
    try:
        model, tokenizer = load(a.ready)
    finally:
        stop.set()
    configs, epochs, steps = CONFIGS, EPOCHS, 0
    if a.trial:
        rows = {k: v[:n] for (k, v), n in zip(rows.items(), (8, 2, 2))}
        configs, epochs, steps = CONFIGS[1:2], 1, 2
    pairs = {k: [encode(r, tokenizer) for r in v] for k, v in rows.items()}
    print({k: len(v) for k, v in rows.items()}, "| dài nhất", max(len(p) + len(q) for v in pairs.values() for p, q in v), "token |", torch.cuda.get_device_name(0), DTYPE)
    a.out.mkdir(parents=True, exist_ok=True)

    n_train, n_dev, n_test = (len(rows[k]) for k in ("train", "dev", "test"))
    if a.epochs:
        epochs = a.epochs
    learned = min(steps * BATCH, n_train) if steps else n_train * epochs
    missing = lambda name: not (a.out / f"{name}.json").exists()
    fits = sum(missing(f"fit_{n}") for n in range(len(configs)))
    asked = 0 if a.learn_only else n_test + sum(len(rows[k]) for k in ("dev", "test") if missing(f"before_{k}")) + n_dev * sum(missing(f"run_{n}") for n in range(len(configs)))
    PROGRESS.plan(ANSWER * asked + fits * (LEARN * learned + LOOK * n_dev * (epochs + 1)))

    def once(name: str, work):  # a free Colab machine can vanish: what is in --out already is not done again
        path = a.out / f"{name}.json"
        if not path.exists():
            path.with_suffix(".tmp").write_text(json.dumps(work(), ensure_ascii=False), "utf-8")
            path.with_suffix(".tmp").replace(path)
        return json.loads(path.read_text("utf-8"))

    for n, config in enumerate(configs):
        if not missing(f"fit_{n}"):
            print(f"đã học {config} từ lần chạy trước", flush=True)
            continue
        tuned, curve = fit(model, config, pairs["train"], pairs["dev"], epochs, steps, a.out / f"lora_{n}")
        once(f"fit_{n}", lambda: {"config": config, "curve": curve, "folder": f"lora_{n}"})
        model = tuned.unload()
        del tuned
        gc.collect()
        torch.cuda.empty_cache()
    if a.learn_only:
        return print("Học xong. Chấm điểm: chạy lại không có --learn-only", flush=True)

    from peft import PeftModel

    before = {k: once(f"before_{k}", lambda: examine(model, tokenizer, rows[k], pairs[k])) for k in ("dev", "test")}
    print(f"chưa học: dev {before['dev']['zac']:.1f} điểm (đúng công cụ {before['dev']['tool']:.0%})", flush=True)
    runs = []
    for n in range(len(configs)):
        run = once(f"fit_{n}", None)
        if missing(f"run_{n}"):
            tuned = PeftModel.from_pretrained(model, a.out / run["folder"])
            once(f"run_{n}", lambda: run | {"dev": examine(tuned, tokenizer, rows["dev"], pairs["dev"])})
            model = tuned.unload()
        runs.append(once(f"run_{n}", None))
        print(f"  {run['config']}: dev {runs[-1]['dev']['zac']:.1f} điểm (đúng công cụ {runs[-1]['dev']['tool']:.0%})", flush=True)

    # Dev chooses; the test part is looked at once, for the chosen one only.
    best = max(runs, key=lambda r: (r["dev"]["zac"], -min(e["dev"] for e in r["curve"][1:])))
    final = PeftModel.from_pretrained(model, a.out / best["folder"])
    test = examine(final, tokenizer, rows["test"], pairs["test"])
    (a.out / "ket_qua.json").write_text(json.dumps({"model": f"{MODEL}@{REVISION}", "gpu": torch.cuda.get_device_name(0), "sizes": {k: len(v) for k, v in rows.items()},
                                                    "before": before, "runs": runs, "chosen": best["folder"], "test": test}, ensure_ascii=False, indent=1), "utf-8")
    draw(runs, a.out / "loss.png")
    print(f"\nChọn {best['config']} ({best['folder']}). Test {len(rows['test'])} câu, thang 100 của ZAC: chưa học {before['test']['zac']:.1f}, học xong {test['zac']:.1f}")
    for r in test["rows"]:
        if r["zac"] < 1:
            print(f"  SAI {r['id']} {r['cau'][:80]!r}\n      cần {r['can']}\n      ra  {r['ra']}")


if __name__ == "__main__":
    main()
