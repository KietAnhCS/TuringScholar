"""LifeMateAgent unchanged, with a transformers backend in place of vLLM (which does not run on Windows)."""
from __future__ import annotations

import contextlib
import threading
from collections.abc import Iterator

from settings import MAX_LEN, load_model

from modules.agent.lifemate import LifeMateAgent
from modules.agent.v9.contract import V9Config
from modules.llm.chat import ChatTemplate


class LaptopBackend(ChatTemplate):
    thinking = True
    workers = 1
    max_new_tokens = 640
    repetition_penalty = 1.0
    fast = False

    def __init__(self, adapter: str | None = None):
        self.model, self.tok = load_model(adapter)
        self.model.eval()
        self.peak_context_tokens = 0

    def _one_stop(self, prompt: str, max_tokens: int, stop: list[str] | None = None) -> tuple[str, str]:
        import torch

        inputs = self.tok(prompt, add_special_tokens=False, return_tensors="pt").to("cuda")
        length = inputs.input_ids.shape[1]
        extra = {"stop_strings": stop, "tokenizer": self.tok} if stop else {}
        with torch.inference_mode():
            out = self.model.generate(**inputs, max_new_tokens=max_tokens, do_sample=False, use_cache=True,
                                      eos_token_id=self.tok.eos_token_id, pad_token_id=self.tok.eos_token_id,
                                      repetition_penalty=self.repetition_penalty, **extra)
        new = out[0, length:]
        self.peak_context_tokens = max(self.peak_context_tokens, length + len(new))
        return self.tok.decode(new, skip_special_tokens=False), "stop"

    def stream(self, prompt: str, max_tokens: int, adapter: bool = True, special: bool = False) -> Iterator[str]:
        """The answer piece by piece. Closing the generator stops the model at the next token.

        adapter=False answers with the base model; special=True keeps markers such as <tool_call>."""
        import torch
        from transformers import StoppingCriteria, StoppingCriteriaList, TextIteratorStreamer

        stopped, failure = threading.Event(), []

        class Stop(StoppingCriteria):
            def __call__(self, ids, scores, **_):
                return torch.full((ids.shape[0],), stopped.is_set(), device=ids.device)

        inputs = self.tok(prompt, add_special_tokens=False, return_tensors="pt").to("cuda")
        pieces = TextIteratorStreamer(self.tok, skip_prompt=True, skip_special_tokens=not special)
        plain = not adapter and hasattr(self.model, "disable_adapter")

        def work():
            try:
                with torch.inference_mode(), self.model.disable_adapter() if plain else contextlib.nullcontext():
                    self.model.generate(**inputs, max_new_tokens=max_tokens, do_sample=False, use_cache=True,
                                        eos_token_id=self.tok.eos_token_id, pad_token_id=self.tok.eos_token_id,
                                        repetition_penalty=self.repetition_penalty, streamer=pieces,
                                        stopping_criteria=StoppingCriteriaList([Stop()]))
            except Exception as exc:  # handed to the reader below; without end() it would wait for ever
                failure.append(exc)
                pieces.end()

        worker = threading.Thread(target=work, daemon=True)
        worker.start()
        try:
            yield from (piece for piece in pieces if piece)
            if failure:
                raise failure[0]
        finally:
            stopped.set()
            worker.join()

    def generate_capped(self, prompts: list[str], max_tokens: int) -> list[str]:
        return [self._one_stop(p, max_tokens)[0] for p in prompts]

    def generate(self, prompts: list[str], episodes=None) -> list[str]:
        return self.generate_capped(prompts, self.max_new_tokens)


class LaptopAgent(LifeMateAgent):
    def __init__(self, adapter: str | None = None, transcriber=None):
        cfg = V9Config.from_env(default_preset="aod2")
        cfg.max_model_len = MAX_LEN
        cfg.think_budget, cfg.action_budget, cfg.loop_detect = 256, 384, None
        super().__init__(cfg, transcriber=transcriber)
        self.adapter = adapter

    def build_backend(self):
        return LaptopBackend(self.adapter)
