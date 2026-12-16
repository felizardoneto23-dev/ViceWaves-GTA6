"""Gera falas ANIMADAS (locutor de radio) com Chatterbox Multilingual na GPU.

Roda no ambiente isolado tools/.venv. Recebe um JSON com a lista de falas e grava um WAV
por fala. Usado pela fabrica de vinhetas (vinheta_fabrica.py) quando --motor chatterbox.

    tools\\.venv\\Scripts\\python.exe tools\\voz_animada.py pedidos.json

pedidos.json: [{"texto": "...", "lingua": "pt", "out": "C:/.../f0.wav",
                "animacao": 0.85, "cfg": 0.3, "ref": null}, ...]
  animacao (exaggeration): 0.25 calmo .. 0.5 normal .. 0.9+ bem animado
  cfg: menor = fala mais solta e rapida (0.3 combina com animacao alta)
  ref: WAV de voz de referencia opcional (sem ref usa a voz padrao do modelo)
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

import torch
import torchaudio as ta
from chatterbox.mtl_tts import ChatterboxMultilingualTTS


def main() -> None:
    pedidos = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    device = "cuda" if torch.cuda.is_available() else "cpu"
    model = ChatterboxMultilingualTTS.from_pretrained(device=device)
    torch.manual_seed(1215)
    for p in pedidos:
        kw = dict(language_id=p.get("lingua", "pt"),
                  exaggeration=float(p.get("animacao", 0.85)),
                  cfg_weight=float(p.get("cfg", 0.3)))
        if p.get("ref"):
            kw["audio_prompt_path"] = p["ref"]
        wav = model.generate(p["texto"], **kw)
        ta.save(p["out"], wav.detach().cpu(), model.sr)
        print(f"[ok] {p['lingua']} {p['texto']}", flush=True)


if __name__ == "__main__":
    main()
