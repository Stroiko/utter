"""Step 3: LoRA fine-tune of Qwen3-0.6B on data/train.jsonl, then merge into a plain model folder.

Loss is on the answer only (the system prompt and the dictation are masked). Thinking is off, the
same way the app will run it. Settings follow small public dictation-cleanup fine-tunes:
LoRA r16 / alpha 32 / dropout 0.05 on all linear layers, lr 2e-4 cosine, 2 epochs.

Run: <venv>/python training/train.py   (writes out/merged/; set UTTER_BASE_MODEL to use a local copy)
"""

import json
import os
import pathlib
import random
import sys

import torch
from peft import LoraConfig, get_peft_model
from transformers import AutoModelForCausalLM, AutoTokenizer, Trainer, TrainingArguments

HERE = pathlib.Path(__file__).parent
# A local copy of Qwen3-0.6B, or the Hugging Face id (downloaded on first use).
BASE = os.environ.get("UTTER_BASE_MODEL", "Qwen/Qwen3-0.6B")
OUT = HERE / "out"
MAX_LEN = 512
SYSTEM = "Format this dictation. Add quotation marks, list layout and self-corrections where needed; otherwise return it unchanged."


def encode(tok, inp: str, target: str):
    prompt = tok.apply_chat_template(
        [{"role": "system", "content": SYSTEM}, {"role": "user", "content": inp}],
        tokenize=False, add_generation_prompt=True, enable_thinking=False,
    )
    p = tok(prompt, add_special_tokens=False)["input_ids"]
    a = tok(target + "<|im_end|>", add_special_tokens=False)["input_ids"]
    ids = (p + a)[:MAX_LEN]
    labels = ([-100] * len(p) + a)[:MAX_LEN]
    return {"input_ids": ids, "labels": labels}


def collate(batch, pad_id):
    n = max(len(b["input_ids"]) for b in batch)
    ids = torch.full((len(batch), n), pad_id)
    labels = torch.full((len(batch), n), -100)
    mask = torch.zeros((len(batch), n), dtype=torch.long)
    for i, b in enumerate(batch):
        k = len(b["input_ids"])
        ids[i, :k] = torch.tensor(b["input_ids"])
        labels[i, :k] = torch.tensor(b["labels"])
        mask[i, :k] = 1
    return {"input_ids": ids, "labels": labels, "attention_mask": mask}


def main():
    tok = AutoTokenizer.from_pretrained(BASE)
    rows = [json.loads(l) for l in (HERE / "data" / "train.jsonl").open(encoding="utf-8")]
    # Keep "leave it unchanged" at ~45% of what the model sees: over-editing is the main failure
    # mode for small models.
    # Too much "unchanged" makes the model skip edits it should make; too little makes it over-edit.
    rng = random.Random(1)
    same = [r for r in rows if r["skill"] == "same"]
    edits = [r for r in rows if r["skill"] != "same"]
    rows = edits + rng.sample(same, min(len(same), len(edits)))  # ~50/50
    rng.shuffle(rows)
    print(f"{len(rows)} examples, {sum(r['skill'] == 'same' for r in rows) / len(rows):.0%} unchanged")
    data = [encode(tok, r["input"], r["output"]) for r in rows]
    model = AutoModelForCausalLM.from_pretrained(BASE, torch_dtype=torch.bfloat16).to("cuda")
    model = get_peft_model(model, LoraConfig(
        r=16, lora_alpha=32, lora_dropout=0.05, task_type="CAUSAL_LM",
        target_modules=["q_proj", "k_proj", "v_proj", "o_proj", "gate_proj", "up_proj", "down_proj"],
    ))
    model.print_trainable_parameters()
    # Held-out loss (topics never trained on) every quarter epoch; keep the best checkpoint, so a
    # model that starts memorising its templates late in training isn't the one we ship.
    held = [json.loads(l) for l in (HERE / "data" / "test.jsonl").open(encoding="utf-8")]
    random.Random(2).shuffle(held)
    eval_data = [encode(tok, r["input"], r["output"]) for r in held[:500]]
    steps_per_epoch = len(data) // 16
    args = TrainingArguments(
        output_dir=str(OUT / "checkpoints"), num_train_epochs=2, per_device_train_batch_size=16,
        per_device_eval_batch_size=16, learning_rate=2e-4, lr_scheduler_type="cosine", warmup_ratio=0.03,
        bf16=True, logging_steps=25, report_to=[], dataloader_num_workers=0, seed=1,
        eval_strategy="steps", eval_steps=max(50, steps_per_epoch // 4), save_strategy="steps",
        save_steps=max(50, steps_per_epoch // 4), save_total_limit=2, load_best_model_at_end=True,
        metric_for_best_model="eval_loss", greater_is_better=False, disable_tqdm=True,
    )
    trainer = Trainer(model=model, args=args, train_dataset=data, eval_dataset=eval_data,
                      data_collator=lambda b: collate(b, tok.pad_token_id))
    # --resume: continue from the last checkpoint (e.g. after the run was stopped).
    trainer.train(resume_from_checkpoint=True if "--resume" in sys.argv else None)
    for entry in trainer.state.log_history:
        if "eval_loss" in entry:
            print(f"step {entry['step']}: held-out loss {entry['eval_loss']:.4f}")
    print("best checkpoint:", trainer.state.best_model_checkpoint)
    merged = model.merge_and_unload()
    merged.save_pretrained(OUT / "merged", safe_serialization=True)
    tok.save_pretrained(OUT / "merged")
    print("saved", OUT / "merged")


if __name__ == "__main__":
    main()
