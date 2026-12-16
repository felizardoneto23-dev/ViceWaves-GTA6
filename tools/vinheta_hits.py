"""Vinheta estilo "radio de hits via satelite" anos 2000 (so ffmpeg + voz neural).

Formato (estudado de vinhetas de radio jovem brasileira; nenhum audio delas e usado):
  1. stinger de synth + whoosh
  2. locucao grave em ingles, tom de promo ("number one hit music station")
  3. nome da radio "cantado" por um coro: a fala e empilhada em acorde maior
     (fundamental, terca, quinta, oitava) com rubberband + chorus + reverb,
     dobrada por um pad de synth no mesmo acorde
  4. sino/brilho final e corte seco

Uso:
    python tools/vinheta_hits.py --out OUVIR/01_CDR2000_hits.mp3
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

VO_EN = ("Brazil's number one hit music station!", "en-US-ChristopherNeural", "-4%", "+0Hz")
NOME = ("CD-R, Dois Mil!", "pt-BR-AntonioNeural", "-12%", "+0Hz")

# Acorde do coro em semitons acima da fala (maior com oitava) e ganho de cada voz.
CORO = [(0, 1.0), (4, 0.38), (7, 0.42), (12, 0.28), (-12, 0.18)]
# Notas do pad (Mi maior, brilhante, combina com voz masculina media).
PAD_HZ = [164.81, 207.65, 246.94, 329.63, 415.30]


async def tts(text: str, voice: str, rate: str, pitch: str, out: Path) -> None:
    await edge_tts.Communicate(text, voice, rate=rate, pitch=pitch).save(str(out))


def ff(*args: str) -> None:
    subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", *args], check=True)


def dur(p: Path) -> float:
    return float(subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration",
         "-of", "default=nk=1:nw=1", str(p)],
        capture_output=True, text=True, check=True).stdout.strip())


def build(out: Path) -> None:
    tmp = Path(tempfile.mkdtemp(prefix="vw_hits_"))
    try:
        vo = tmp / "vo.mp3"
        nome = tmp / "nome.mp3"
        asyncio.run(tts(VO_EN[0], VO_EN[1], VO_EN[2], VO_EN[3], vo))
        asyncio.run(tts(NOME[0], NOME[1], NOME[2], NOME[3], nome))
        d_vo, d_nome = dur(vo), dur(nome)

        vo_ms = 700
        coro_ms = vo_ms + int(d_vo * 1000) + 120
        total = (coro_ms + d_nome * 1000 + 1600) / 1000.0
        pad_len = d_nome + 1.6

        stinger = ("(sin(2*PI*880*t)+0.6*sin(2*PI*1318.5*t)+0.4*sin(2*PI*1760*t))"
                   "*exp(-5*t)*0.22")
        whoosh = "(random(0)*2-1)*sin(PI*t/0.7)*0.22"
        sub = "sin(2*PI*(80*t-10*t*t))*exp(-1.8*t)*0.55"
        pad = "+".join(f"sin(2*PI*{f}*t)" for f in PAD_HZ)
        pad = f"({pad})*0.07*min(1,t/0.08)*exp(-0.7*t)"
        bell = ("(sin(2*PI*1318.5*t)+0.5*sin(2*PI*2637*t))*exp(-4*t)*0.18")

        parts = [
            f"aevalsrc='{stinger}':s={SR}:d=0.9,aecho=0.8:0.6:140|280:0.4|0.2,"
            "aformat=channel_layouts=stereo[sting]",
            f"aevalsrc='{whoosh}':s={SR}:d=0.7,highpass=f=1200,aformat=channel_layouts=stereo,"
            "adelay=150|150[wh]",
            # locucao promo: grave encorpado, compressao forte, pouca sala
            "[0:a]aresample=48000,aformat=channel_layouts=stereo,highpass=f=70,"
            "equalizer=f=120:t=q:w=1:g=3,equalizer=f=3500:t=q:w=1:g=3,"
            "acompressor=threshold=-22dB:ratio=6:attack=3:release=90:makeup=7,"
            f"aecho=0.85:0.3:60:0.15,adelay={vo_ms}|{vo_ms}[vo]",
            f"[1:a]aresample=48000,asplit={len(CORO)}" + "".join(f"[c{i}]" for i in range(len(CORO))),
        ]
        coro_labels = []
        for i, (semi, gain) in enumerate(CORO):
            ratio = 2 ** (semi / 12.0)
            parts.append(
                f"[c{i}]rubberband=pitch={ratio:.5f}:formant=preserved,"
                f"volume={gain},aformat=channel_layouts=stereo[cs{i}]"
            )
            coro_labels.append(f"[cs{i}]")
        parts += [
            "".join(coro_labels) + f"amix={len(CORO)}:normalize=0,"
            "chorus=0.7:0.9:40|55:0.3|0.25:0.25|0.3:1.5|2,"
            "highpass=f=140,equalizer=f=4000:t=q:w=1:g=3,"
            "acompressor=threshold=-18dB:ratio=4:attack=5:release=120:makeup=5,"
            f"aecho=0.8:0.6:110|220:0.28|0.14,adelay={coro_ms}|{coro_ms}[coro]",
            f"aevalsrc='{pad}':s={SR}:d={pad_len:.2f},chorus=0.7:0.9:55:0.4:0.25:2,"
            f"aformat=channel_layouts=stereo,adelay={coro_ms}|{coro_ms}[pad]",
            f"aevalsrc='{sub}':s={SR}:d=1.5,aformat=channel_layouts=stereo,"
            f"adelay={coro_ms}|{coro_ms}[sub]",
            f"aevalsrc='{bell}':s={SR}:d=1.4,aecho=0.8:0.6:180|360:0.4|0.25,"
            "aformat=channel_layouts=stereo,"
            f"adelay={coro_ms + int(d_nome * 1000) - 150}|{coro_ms + int(d_nome * 1000) - 150}[bell]",
            "[sting][wh][vo][coro][pad][sub][bell]amix=7:normalize=0,"
            "alimiter=limit=0.89:attack=3:release=60,"
            f"loudnorm=I=-14:TP=-1.0:LRA=7,afade=t=out:st={total - 0.4:.2f}:d=0.4[out]",
        ]
        out.parent.mkdir(parents=True, exist_ok=True)
        ff("-i", str(vo), "-i", str(nome), "-filter_complex", ";".join(parts), "-map", "[out]",
           "-t", f"{total:.2f}", "-ar", str(SR), "-c:a", "libmp3lame", "-b:a", "256k",
           "-metadata", "title=Vinheta CD-R 2000 (hits)", str(out))
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, required=True)
    build(ap.parse_args().out)
