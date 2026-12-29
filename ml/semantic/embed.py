"""Turn articles and queries into vectors for semantic search.

    python ml/semantic/embed.py passages [--model bge-m3]  # data/passages-<model>.json + .bin, what search uses
    python ml/semantic/embed.py corpus  [--model bge-m3]   # data/vectors-<model>.json + .bin, article openings only
    python ml/semantic/embed.py queries [--model bge-m3]   # data/eval/query-vectors-<model>.json

The Rust backend reads the vector files; `serve.py` embeds live queries with the same model.
"""

import argparse
import hashlib
import json
import subprocess
import time
from pathlib import Path
from urllib.parse import urlsplit

import numpy as np
import torch
from transformers import AutoModel, AutoTokenizer

DATA = Path(__file__).resolve().parents[2] / "services" / "search" / "data"

MODELS = {
    # Multilingual: a Vietnamese query can reach an English article.
    "e5": dict(name="intfloat/multilingual-e5-small", query="query: ", passage="passage: ",
               max_length=512, segment=False),
    "e5-base": dict(name="intfloat/multilingual-e5-base", query="query: ", passage="passage: ",
                    max_length=512, segment=False),
    # The one in use. Larger, and less biased towards articles in the language of the query.
    "bge-m3": dict(name="BAAI/bge-m3", query="", passage="", max_length=512, segment=False, pooling="cls"),
    # Vietnamese only, and trained on word-segmented text.
    "bkai": dict(name="bkai-foundation-models/vietnamese-bi-encoder", query="", passage="",
                 max_length=256, segment=True),
}


class Encoder:
    def __init__(self, key: str = "bge-m3", device: str | None = None):
        self.key, self.config = key, MODELS[key]
        self.device = device or ("cuda" if torch.cuda.is_available() else "cpu")
        self.tokenizer = AutoTokenizer.from_pretrained(self.config["name"])
        self.model = AutoModel.from_pretrained(self.config["name"], dtype=torch.float32)
        self.model.to(self.device).eval()

    def encode(self, texts: list[str], kind: str, batch_size: int = 32) -> np.ndarray:
        """Unit-length vectors, so a dot product is the cosine similarity."""
        if self.config["segment"]:
            from underthesea import word_tokenize
            texts = [word_tokenize(t, format="text") for t in texts]
        texts = [self.config[kind] + t for t in texts]
        # Similar lengths together: less padding.
        order = sorted(range(len(texts)), key=lambda i: len(texts[i]))
        out = np.zeros((len(texts), self.model.config.hidden_size), dtype=np.float32)
        for start in range(0, len(texts), batch_size):
            rows = order[start:start + batch_size]
            batch = self.tokenizer([texts[i] for i in rows], padding=True, truncation=True,
                                   max_length=self.config["max_length"], return_tensors="pt").to(self.device)
            with torch.inference_mode(), torch.autocast(self.device, enabled=self.device == "cuda"):
                hidden = self.model(**batch).last_hidden_state
            if self.config.get("pooling") == "cls":
                pooled = hidden[:, 0].float()
            else:
                # Mean over real tokens, not padding.
                mask = batch["attention_mask"].unsqueeze(-1).float()
                pooled = (hidden.float() * mask).sum(1) / mask.sum(1)
            out[rows] = torch.nn.functional.normalize(pooled, dim=1).cpu().numpy()
        return out


def passage(doc: dict) -> str:
    """Title, description and the opening; the tokenizer cuts what does not fit."""
    parts = (doc.get("title"), doc.get("metaDescription"), (doc.get("bodyText") or "")[:2500])
    return ". ".join(p.strip() for p in parts if p and p.strip())


def embed_corpus(key: str, corpus: Path, out: Path = DATA) -> None:
    docs = json.loads(corpus.read_text(encoding="utf-8"))
    texts = [passage(d) for d in docs]
    hashes = [hashlib.sha256(t.encode()).hexdigest()[:16] for t in texts]
    header, matrix = out / f"vectors-{key}.json", out / f"vectors-{key}.bin"

    # After a new crawl only the changed articles are embedded again.
    known = {}
    if header.exists() and matrix.exists():
        old = json.loads(header.read_text(encoding="utf-8"))
        vectors = np.fromfile(matrix, dtype="<f4").reshape(-1, old["dim"])
        if old["model"] == MODELS[key]["name"]:
            known = dict(zip(old["hashes"], vectors))

    missing = [i for i, h in enumerate(hashes) if h not in known]
    print(f"{len(docs)} articles, {len(missing)} to embed")
    if missing:
        encoder, start = Encoder(key), time.time()
        fresh = encoder.encode([texts[i] for i in missing], "passage")
        known.update((hashes[i], v) for i, v in zip(missing, fresh))
        print(f"{time.time() - start:.1f}s on {encoder.device}", end="")
        print(f", {torch.cuda.max_memory_allocated() / 2**30:.2f} GB VRAM" if encoder.device == "cuda" else "")
    result = np.stack([known[h] for h in hashes]).astype("<f4")
    result.tofile(matrix)
    header.write_text(json.dumps(dict(model=MODELS[key]["name"], dim=result.shape[1], hashes=hashes,
                                      urls=[d["url"] for d in docs]), ensure_ascii=False), encoding="utf-8")
    print(f"wrote {matrix} {result.shape}")


def passage_texts(doc: dict, spans: list[list[int]]) -> list[str]:
    """What is embedded: each passage under the title, site and day, because it seldom repeats its subject."""
    host = (urlsplit(doc["url"]).hostname or "").removeprefix("www.")
    day = (doc.get("publishedAt") or "")[:10]
    head = " · ".join(p for p in ((doc.get("title") or "").strip(), host, day) if p)
    body = (doc.get("bodyText") or "").encode()
    return [f"{head}\n{body[start:end].decode()}" for start, end in spans]


def embed_passages(key: str, corpus: Path) -> None:
    """One 8-bit vector per passage. The Rust engine cuts the passages, so that both sides mean the same ones."""
    docs = json.loads(corpus.read_text(encoding="utf-8"))
    spans_file = DATA / "passage-spans.jsonl"
    subprocess.run(["cargo", "run", "--release", "--quiet", "--bin", "passage_spans", "--", str(corpus), str(spans_file)],
                   cwd=DATA.parent, check=True)
    with open(spans_file, encoding="utf-8") as lines:
        cut = [json.loads(line) for line in lines]
    spans_file.unlink()
    if [c["url"] for c in cut] != [d["url"] for d in docs]:
        raise SystemExit("the passages do not belong to this corpus")
    texts = [passage_texts(d, c["spans"]) for d, c in zip(docs, cut)]
    hashes = [hashlib.sha256("\0".join(t).encode()).hexdigest()[:16] for t in texts]
    header, matrix = DATA / f"passages-{key}.json", DATA / f"passages-{key}.bin"

    # After a new crawl only new and changed articles are embedded again.
    known, dim = {}, 0
    if header.exists() and matrix.exists():
        old = json.loads(header.read_text(encoding="utf-8"))
        if old["model"] == MODELS[key]["name"]:
            dim, row = old["dim"], 0
            vectors = np.fromfile(matrix, dtype=np.int8).reshape(-1, dim)
            for article in old["articles"]:
                known[article["hash"]] = vectors[row:row + article["passages"]]
                row += article["passages"]

    missing = [i for i, h in enumerate(hashes) if h not in known and texts[i]]
    print(f"{len(docs)} articles, {len(missing)} to embed, {sum(len(texts[i]) for i in missing)} passages", flush=True)
    if missing:
        encoder, start = Encoder(key), time.time()
        dim = encoder.model.config.hidden_size
        for part in range(0, len(missing), 400):  # small enough to show progress and keep memory low
            rows = missing[part:part + 400]
            fresh = np.round(encoder.encode([t for i in rows for t in texts[i]], "passage") * 127).astype(np.int8)
            for i, of_article in zip(rows, np.split(fresh, np.cumsum([len(texts[i]) for i in rows])[:-1])):
                known[hashes[i]] = of_article
            print(f"{min(part + 400, len(missing))}/{len(missing)} articles, {time.time() - start:.0f}s on {encoder.device}", flush=True)

    # Both files are complete before either replaces the old one.
    new_header, new_matrix = header.with_suffix(".json.tmp"), matrix.with_suffix(".bin.tmp")
    with open(new_matrix, "wb") as out:
        for h, t in zip(hashes, texts):
            if t:
                out.write(known[h].tobytes())
    articles = [dict(url=d["url"], bodySha256=c["bodySha256"], passages=len(t), hash=h) for d, c, t, h in zip(docs, cut, texts, hashes)]
    new_header.write_text(json.dumps(dict(model=MODELS[key]["name"], dim=dim, articles=articles), ensure_ascii=False), encoding="utf-8")
    new_matrix.replace(matrix)
    new_header.replace(header)
    print(f"wrote {matrix}: {sum(map(len, texts))} passages of {len(docs)} articles")


def embed_queries(key: str) -> None:
    queries = [q["query"] for q in json.loads((DATA / "eval" / "queries.json").read_text(encoding="utf-8"))]
    vectors = Encoder(key).encode(queries, "query")
    path = DATA / "eval" / f"query-vectors-{key}.json"
    path.write_text(json.dumps({q: [round(float(x), 6) for x in v] for q, v in zip(queries, vectors)},
                               ensure_ascii=False), encoding="utf-8")
    print(f"wrote {path}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=["passages", "corpus", "queries"])
    parser.add_argument("--model", choices=MODELS, default="bge-m3")
    parser.add_argument("--corpus", type=Path, default=DATA / "scholar" / "documents.json")
    parser.add_argument("--out", type=Path, default=DATA, help="where `corpus` writes the article vectors")
    args = parser.parse_args()
    if args.what == "passages":
        embed_passages(args.model, args.corpus)
    elif args.what == "corpus":
        embed_corpus(args.model, args.corpus, args.out)
    else:
        embed_queries(args.model)
