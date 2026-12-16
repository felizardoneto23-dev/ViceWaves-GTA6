"""Casa o timbre das risadas com o dos locutores (conversao de voz Chatterbox) e mede o ganho.

    tools\\.venv\\Scripts\\python.exe tools\\risadas_timbre.py <pasta_risadas>
A pasta tem ref_homem.wav, ref_mulher.wav e clipes/{homem,mulher}_*.wav. Grava os clipes
convertidos em <pasta>/casadas/ e imprime a semelhanca de timbre (cosseno do embedding do
VoiceEncoder: 1.0 = mesma voz) antes e depois.
"""

from __future__ import annotations

import sys
from pathlib import Path

import librosa
import numpy as np
import torch
import torchaudio as ta
from chatterbox.models.voice_encoder import VoiceEncoder
from chatterbox.vc import REPO_ID, ChatterboxVC
from huggingface_hub import hf_hub_download
from safetensors.torch import load_file


def emb(ve: VoiceEncoder, path: Path) -> np.ndarray:
    y, _ = librosa.load(str(path), sr=16000)
    e = ve.embeds_from_wavs([y], sample_rate=16000).mean(axis=0)
    return e / (np.linalg.norm(e) + 1e-9)


def main() -> None:
    raiz = Path(sys.argv[1])
    dev = "cuda" if torch.cuda.is_available() else "cpu"
    ve = VoiceEncoder()
    ve.load_state_dict(load_file(hf_hub_download(REPO_ID, "ve.safetensors")))
    ve.to(dev).eval()
    vc = ChatterboxVC.from_pretrained(dev)
    (raiz / "casadas").mkdir(exist_ok=True)
    for quem in ("homem", "mulher"):
        ref = raiz / f"ref_{quem}.wav"
        e_ref = emb(ve, ref)
        vc.set_target_voice(str(ref))
        for clip in sorted((raiz / "clipes").glob(f"{quem}_*.wav")):
            antes = float(emb(ve, clip) @ e_ref)
            wav = vc.generate(str(clip))
            out = raiz / "casadas" / clip.name
            ta.save(str(out), wav, vc.sr)
            depois = float(emb(ve, out) @ e_ref)
            print(f"[ok] {clip.name:28s} timbre antes={antes:.3f} depois={depois:.3f}", flush=True)


if __name__ == "__main__":
    main()
