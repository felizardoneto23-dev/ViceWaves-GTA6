"""Vinheta CD-R 2000 montada so com ffmpeg (efeitos e batida sintetizados) + voz neural PT-BR.

Estilo locutor animado de radio jovem anos 2000: fala solta, nome da radio com eco em
cascata e bordao no fim ("aqui so toca as boas"), sobre uma batida leve a 128 BPM.
Referencia de clima: gravacao do usuario (fala informal, ~9 s, bordao no final).
Uso:
    python tools/vinheta_ffmpeg.py --out OUVIR/01_CDR2000.mp3
"""

from __future__ import annotations

import argparse
import asyncio
import shutil
import subprocess
import tempfile
from pathlib import Path

import edge_tts

SR = 48000
VOZ = "pt-BR-AntonioNeural"

# (texto, velocidade, tom) -- exclamacoes dao a entonacao animada; tom sem alteracao para nao robotizar
FALA = ("E aí, galera! Os hits que tocam as melhores tão aqui, na", "+10%", "+0Hz")
NOME = ("CD-R, Dois Mil!", "+2%", "+0Hz")
BORDAO = ("Aqui só toca as boas!", "+8%", "+0Hz")

BEAT = 60.0 / 128.0  # 128 BPM


async def tts(text: str, out: Path, rate: str, pitch: str) -> None:
    await edge_tts.Communicate(text, VOZ, rate=rate, pitch=pitch).save(str(out))


def ff(*args: str) -> None:
    subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", *args], check=True)


def dur(p: Path) -> float:
    return float(subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration",
         "-of", "default=nk=1:nw=1", str(p)],
        capture_output=True, text=True, check=True).stdout.strip())


# Cadeia de voz de radio FM: corta grave, brilho na presenca, compressao firme.
VOICE_CHAIN = ("aresample=48000,aformat=channel_layouts=stereo,"
               "highpass=f=100,equalizer=f=3000:t=q:w=1.1:g=4,"
               "acompressor=threshold=-19dB:ratio=5:attack=4:release=80:makeup=6")


def build(out: Path) -> None:
    tmp = Path(tempfile.mkdtemp(prefix="vw_vinheta_"))
    try:
        files = []
        for i, (text, rate, pitch) in enumerate((FALA, NOME, BORDAO)):
            p = tmp / f"v{i}.mp3"
            asyncio.run(tts(text, p, rate, pitch))
            files.append(p)
        d1, d2, d3 = (dur(p) for p in files)

        intro_ms = 650
        nome_ms = intro_ms + int(d1 * 1000) - 120          # nome colado no fim da fala
        bordao_ms = nome_ms + int(d2 * 1000) + 150          # deixa o eco respirar
        total = (bordao_ms + d3 * 1000 + 800) / 1000.0
        riser_ms = max(0, nome_ms - 900)

        # Efeitos sintetizados (aevalsrc):
        laser = "sin(2*PI*(3200*t-6650*t*t))*exp(-9*t)*0.5"
        glitch = "sin(2*PI*1400*t)*(mod(floor(t*40),2))*0.28*exp(-3*t)"
        sub = "sin(2*PI*(95*t-14*t*t))*exp(-1.6*t)*0.6"
        stab = ("(sin(2*PI*523.25*t)+sin(2*PI*659.25*t)+sin(2*PI*783.99*t)"
                "+0.5*sin(2*PI*1046.5*t))*0.15*exp(-2.2*t)")
        riser = "(random(0)*2-1)*(t/0.9)*(t/0.9)*0.25"
        # Batida 128 BPM: bumbo (seno 150->50 Hz) em cada tempo + chimbal no contratempo.
        b = f"{BEAT:.5f}"
        kick = f"sin(2*PI*(50*mod(t,{b})+3.3*(1-exp(-30*mod(t,{b})))))*exp(-9*mod(t,{b}))*0.42"
        hat = f"(random(1)*2-1)*exp(-55*mod(t+{BEAT / 2:.5f},{b}))*0.10"
        bed_len = total - intro_ms / 1000.0

        fc = (
            f"aevalsrc='{laser}':s={SR}:d=0.24,asplit=2[l1][l2];"
            "[l2]adelay=180|180[l2d];"
            "[l1][l2d]amix=2:normalize=0,aformat=channel_layouts=stereo[lasers];"
            f"aevalsrc='{glitch}':s={SR}:d=0.45,aformat=channel_layouts=stereo,adelay=420|420[glit];"
            # batida entra junto com a fala e fica baixa por baixo da voz
            f"aevalsrc='{kick}':s={SR}:d={bed_len:.2f},lowpass=f=180[k];"
            f"aevalsrc='{hat}':s={SR}:d={bed_len:.2f},highpass=f=7000[h];"
            f"[k][h]amix=2:normalize=0,aformat=channel_layouts=stereo,volume=0.8,"
            f"afade=t=in:d=0.3,afade=t=out:st={bed_len - 0.9:.2f}:d=0.9,"
            f"adelay={intro_ms}|{intro_ms}[bed];"
            f"[0:a]{VOICE_CHAIN},adelay={intro_ms}|{intro_ms}[v1];"
            f"aevalsrc='{riser}':s={SR}:d=0.9,highpass=f=1800,aformat=channel_layouts=stereo,"
            f"adelay={riser_ms}|{riser_ms}[ris];"
            f"[1:a]{VOICE_CHAIN},aecho=0.9:0.75:180|360|540:0.5|0.32|0.18,"
            f"adelay={nome_ms}|{nome_ms}[v2];"
            f"aevalsrc='{sub}':s={SR}:d=1.4,aformat=channel_layouts=stereo,adelay={nome_ms}|{nome_ms}[subd];"
            f"aevalsrc='{stab}':s={SR}:d=1.8,aformat=channel_layouts=stereo,"
            f"aecho=0.8:0.6:120:0.35,adelay={nome_ms}|{nome_ms}[stabd];"
            f"[2:a]{VOICE_CHAIN},aecho=0.8:0.5:120:0.22,adelay={bordao_ms}|{bordao_ms}[v3];"
            "[lasers][glit][bed][v1][ris][v2][subd][stabd][v3]amix=9:normalize=0,"
            "alimiter=limit=0.89:attack=3:release=60,"
            f"loudnorm=I=-14:TP=-1.0:LRA=7,afade=t=out:st={total - 0.5:.2f}:d=0.5[out]"
        )

        out.parent.mkdir(parents=True, exist_ok=True)
        ff(*[x for p in files for x in ("-i", str(p))],
           "-filter_complex", fc, "-map", "[out]",
           "-t", f"{total:.2f}", "-ar", str(SR), "-c:a", "libmp3lame", "-b:a", "256k",
           "-metadata", "title=Vinheta CD-R 2000", str(out))
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, required=True)
    build(ap.parse_args().out)
