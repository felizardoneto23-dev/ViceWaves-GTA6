"""Gera risadas reais com Chatterbox Turbo (tags [laugh]/[chuckle]) na voz dos locutores.

O Turbo so fala ingles, mas risada nao tem lingua: geramos so a risada, com o timbre de
uma referencia (>5 s) montada a partir das falas ja geradas de cada locutor, e a fabrica
de vinhetas encaixa o clipe na conversa em portugues.

    tools\\.venv\\Scripts\\python.exe tools\\risadas.py <ref_homem.wav> <ref_mulher.wav> <pasta_saida>
"""

from __future__ import annotations

import sys
from pathlib import Path

import torch
import torchaudio as ta
from chatterbox.tts_turbo import ChatterboxTurboTTS

TEXTOS = {
    "gargalhada": "[laugh] [laugh]",
    "risada": "Hahaha [laugh]",
    "risadinha": "[chuckle]",
}


def main() -> None:
    ref_h, ref_m, out = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
    out.mkdir(parents=True, exist_ok=True)
    device = "cuda" if torch.cuda.is_available() else "cpu"
    model = ChatterboxTurboTTS.from_pretrained(device=device)
    for quem, ref in (("homem", ref_h), ("mulher", ref_m)):
        model.prepare_conditionals(str(ref))
        for nome, texto in TEXTOS.items():
            for take in range(3):
                torch.manual_seed(100 + take)
                wav = model.generate(texto)
                p = out / f"{quem}_{nome}_{take}.wav"
                ta.save(str(p), wav.detach().cpu(), model.sr)
                print(f"[ok] {p.name} {wav.shape[-1] / model.sr:.2f}s", flush=True)


if __name__ == "__main__":
    main()
