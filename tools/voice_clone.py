"""ViceWaves GPU Voice Cloner — Records from Fifine Mic & clones voice on NVIDIA CUDA.

Uses an isolated virtual environment (`tools/.venv`) with PyTorch CUDA + Chatterbox
Multilingual (PT-BR) and pipes the cloned audio directly into `vinheta_studio.py`
for Jovem Pan FM broadcast mastering, SFX, beds, and tail echo.

Examples:
    tools\\.venv\\Scripts\\python.exe tools\\voice_clone.py --list-mics
    tools\\.venv\\Scripts\\python.exe tools\\voice_clone.py --record --out tools\\minha_voz_ref.wav
    tools\\.venv\\Scripts\\python.exe tools\\voice_clone.py --demo-clone --ref tools\\minha_voz_ref.wav
    tools\\.venv\\Scripts\\python.exe tools\\voice_clone.py --say "Você está na CD-R Dois Mil!" --ref tools\\minha_voz_ref.wav --preset cdr2000 --out out.mp3
"""

from __future__ import annotations

import argparse
import re
import sys
import tempfile
import time
from pathlib import Path

import numpy as np
from scipy import signal
from scipy.io import wavfile

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

from vinheta_studio import (  # noqa: E402
    SR,
    STATION_PRESETS,
    find_ffmpeg_pair,
    master_vinheta,
    master_vinheta_segments,
)

DEFAULT_PREVIEW_CLONE_DIR = Path(
    r"C:\Jogos_C\GTA_VI_Vodka\scripts\vicewaves_stations\.preview_vinhetas_clone"
)

WARMUP_SCRIPT = (
    "Fala galera, aqui é o Felizardo na área! Pode aumentar o som do carro porque a noite "
    "em Vice City tá só começando. Hoje o clima tá perfeito pra pegar a estrada, curtir cada "
    "curva com o vidro aberto e deixar o grave bater forte na caixa. Sem pressa, respirando "
    "fundo, trazendo aquele estilo clássico de rádio FM que arrepia quando a batida entra. "
    "Se prepara que a programação de hoje tá pesada... Segura essa pedrada e receba!"
)


def list_input_devices() -> list[tuple[int, str, str]]:
    import sounddevice as sd

    hostapis = sd.query_hostapis()
    out: list[tuple[int, str, str]] = []
    for idx, dev in enumerate(sd.query_devices()):
        if int(dev.get("max_input_channels", 0)) > 0:
            ha_idx = int(dev.get("hostapi", 0))
            ha_name = (
                str(hostapis[ha_idx].get("name", ""))
                if 0 <= ha_idx < len(hostapis)
                else ""
            )
            out.append((idx, str(dev.get("name", f"Device {idx}")), ha_name))
    return out


def find_fifine_input_device() -> tuple[int | None, str]:
    import sounddevice as sd

    devices = list_input_devices()
    fifine_hits = [d for d in devices if "fifine" in d[1].lower()]
    if fifine_hits:
        def priority(item: tuple[int, str, str]) -> int:
            ha = item[2].lower()
            if "wasapi" in ha:
                return 0
            if "directsound" in ha:
                return 1
            if "mme" in ha:
                return 2
            return 3

        fifine_hits.sort(key=priority)
        chosen = fifine_hits[0]
        return chosen[0], f"{chosen[1]} [{chosen[2]}]"

    default_in = sd.default.device[0] if isinstance(sd.default.device, (list, tuple)) else sd.default.device
    if isinstance(default_in, int) and default_in >= 0:
        for idx, name, ha in devices:
            if idx == default_in:
                return idx, f"{name} [{ha}]"
    return None, "Microfone padrão do Windows"


def record_voice_sample(out_wav: Path, seconds: float = 0.0) -> Path:
    import sounddevice as sd

    dev_idx, dev_label = find_fifine_input_device()
    print("")
    print("=" * 72)
    print(f" Microfone selecionado: {dev_label}")
    print("=" * 72)
    print("\nLeia o roteiro abaixo sem pressa, com voz firme e pausas naturais:\n")
    print(f'  "{WARMUP_SCRIPT}"\n')

    if seconds > 0.0:
        for sec in (3, 2, 1):
            print(f"Começando em {sec}...", flush=True)
            time.sleep(0.95)
        print(f"\n>>> GRAVANDO ({seconds:.0f}s) — PODE FALAR AGORA! <<<\n", flush=True)
        frames = int(max(3.0, seconds) * SR)
        audio = sd.rec(frames, samplerate=SR, channels=1, dtype="float32", device=dev_idx)
        sd.wait()
        mono = audio[:, 0].astype(np.float32)
    else:
        input("Pressione ENTER quando estiver pronto para começar a gravar...")
        chunks: list[np.ndarray] = []

        def _cb(indata, frames, time_info, status):  # noqa: ARG001
            chunks.append(indata[:, 0].copy())

        print(
            "\n>>> GRAVANDO SEM LIMITE! Fale no seu tempo e pressione ENTER para PARAR <<<\n",
            flush=True,
        )
        with sd.InputStream(
            samplerate=SR,
            channels=1,
            dtype="float32",
            device=dev_idx,
            callback=_cb,
        ):
            input()

        if not chunks:
            raise RuntimeError("Nenhum áudio foi capturado do microfone.")
        mono = np.concatenate(chunks).astype(np.float32)

    print(">>> Gravação encerrada! Limpando e normalizando...\n", flush=True)
    sos = signal.butter(3, 75.0 / (0.5 * SR), btype="high", output="sos")
    mono = signal.sosfilt(sos, mono).astype(np.float32)

    peak = float(np.max(np.abs(mono)))
    if peak < 1e-4:
        raise RuntimeError(
            "Áudio captado ficou muito baixo/mudo. Confira se o microfone não está no mudo."
        )

    # Trim dead silence at very start/end while keeping 0.25s natural room margin
    active = np.where(np.abs(mono) > peak * 0.012)[0]
    if len(active) > 0:
        pad = int(0.25 * SR)
        i0 = max(0, int(active[0]) - pad)
        i1 = min(len(mono), int(active[-1]) + pad)
        mono = mono[i0:i1]

    dur_captured = len(mono) / SR
    if dur_captured < 2.5:
        raise RuntimeError(
            f"Gravação ficou muito curta ({dur_captured:.1f}s). Fale por pelo menos 6 segundos."
        )

    # Peak normalize to -2.0 dBFS cleanly
    mono = np.clip(mono * (0.794 / float(np.max(np.abs(mono)))), -0.98, 0.98).astype(np.float32)

    out_wav.parent.mkdir(parents=True, exist_ok=True)
    wavfile.write(str(out_wav), SR, mono)
    print(f"[OK] Referência de voz salva ({dur_captured:.1f}s): {out_wav}")
    return out_wav


def _load_cloner():
    import torch
    from chatterbox.mtl_tts import ChatterboxMultilingualTTS

    device = "cuda" if torch.cuda.is_available() else "cpu"
    gpu_name = torch.cuda.get_device_name(0) if device == "cuda" else "CPU"
    print(f"Carregando modelo neural de clonagem em [{device.upper()} - {gpu_name}]...")
    model = ChatterboxMultilingualTTS.from_pretrained(device=device)
    return model


_PTBR_PHONETIC_RULES: tuple[tuple[re.Pattern[str], str], ...] = (
    (re.compile(r"\bVice\s+City\b", re.IGNORECASE), "Váisse Ciri"),
    (re.compile(r"\bViceWaves\b", re.IGNORECASE), "Váisse Uêives"),
    (re.compile(r"\bAfterhours\b", re.IGNORECASE), "Áfter Áuers"),
    (re.compile(r"\bRewind\b", re.IGNORECASE), "Riuáind"),
    (re.compile(r"\bSubZero\b", re.IGNORECASE), "Sâb Zírou"),
    (re.compile(r"\bdrive-thru\b", re.IGNORECASE), "dráive trú"),
    (re.compile(r"\bBluetooth\b", re.IGNORECASE), "Blútuf"),
    (re.compile(r"\bplaylist\b", re.IGNORECASE), "plêilist"),
)


def _tts_phonetic_ptbr(text: str) -> str:
    """Converts English loanwords to PT-BR phonetic spelling strictly for spoken TTS."""
    out = text
    for pat, repl in _PTBR_PHONETIC_RULES:
        out = pat.sub(repl, out)
    return out


def _generate_cloned_wav(
    model,
    text: str,
    ref_wav: Path,
    out_wav: Path,
    exaggeration: float = 0.50,
    cfg_weight: float = 0.32,
) -> None:
    import torchaudio as ta

    spoken_text = _tts_phonetic_ptbr(text)
    wav = model.generate(
        spoken_text,
        language_id="pt",
        audio_prompt_path=str(ref_wav),
        exaggeration=exaggeration,
        cfg_weight=cfg_weight,
    )
    ta.save(str(out_wav), wav.detach().cpu(), model.sr)


def cmd_say(
    text: str,
    ref_wav: Path,
    preset_key: str,
    out_mp3: Path,
    exaggeration: float,
    cfg_weight: float,
    title: str | None,
    dramatic_stop: bool = False,
) -> None:
    if not ref_wav.is_file():
        raise FileNotFoundError(f"Arquivo de voz de referência não encontrado: {ref_wav}")
    if preset_key not in STATION_PRESETS:
        raise ValueError(f"Preset desconhecido: {preset_key}")
    ffmpeg_exe, _ = find_ffmpeg_pair()
    model = _load_cloner()
    parts = [p.strip() for p in text.split("||") if p.strip()]
    if not parts:
        raise ValueError("Texto vazio informado em --say.")
    with tempfile.TemporaryDirectory(prefix="vw_clone_") as td:
        tdir = Path(td)
        segments: list[tuple[Path, float]] = []
        for idx, phrase in enumerate(parts):
            raw_wav = tdir / f"cloned_seg_{idx}.wav"
            _generate_cloned_wav(
                model,
                text=phrase,
                ref_wav=ref_wav,
                out_wav=raw_wav,
                exaggeration=exaggeration,
                cfg_weight=cfg_weight,
            )
            pause_s = 0.58 if (dramatic_stop and idx == len(parts) - 2) else (0.38 if idx < len(parts) - 1 else 0.0)
            segments.append((raw_wav, pause_s))
        master_vinheta_segments(
            ffmpeg_exe=ffmpeg_exe,
            segments=segments,
            preset_key=preset_key,
            out_mp3=out_mp3,
            dramatic_stop_before_last=dramatic_stop,
            title=title or out_mp3.stem,
            artist="ViceWaves Clone Studio",
        )
    print(f"[OK] Vinheta clonada criada: {out_mp3}")


def cmd_demo_clone(ref_wav: Path, out_dir: Path) -> list[Path]:
    if not ref_wav.is_file():
        raise FileNotFoundError(f"Arquivo de voz de referência não encontrado: {ref_wav}")
    ffmpeg_exe, _ = find_ffmpeg_pair()
    model = _load_cloner()
    out_dir.mkdir(parents=True, exist_ok=True)

    demos = [
        (
            "01_CDR_2000__MinhaVoz_JovemPan.mp3",
            "cdr2000",
            0.52,
            0.32,
            False,
            [
                ("Fala galera, pode aumentar o som do carro!", 0.36),
                ("Direto do seu porta-CDs, só os clássicos que marcaram época.", 0.42),
                ("Você tá ligado na CD-R Dois Mil!", 0.0),
            ],
            "Chamada CD-R 2000",
        ),
        (
            "04_Afterhours__noite_receba__Starboy.mp3",
            "afterhours",
            0.55,
            0.30,
            True,
            [
                ("A madrugada caiu em Vice City e você já tá na pista.", 0.38),
                ("Segura a batida que a próxima já tá chegando.", 0.65),
                ("Na Afterhours... Receba!", 0.0),
            ],
            "Noite Receba",
        ),
        (
            "11_Chuva_e_Madrugada__MinhaVoz_LoFi.mp3",
            "chuva",
            0.32,
            0.28,
            False,
            [
                ("A chuva cai lá fora, a estrada tá tranquila.", 0.52),
                ("Respira fundo, diminui o ritmo...", 0.48),
                ("E curte o momento na Chuva e Madrugada.", 0.0),
            ],
            "Clima de Chuva",
        ),
    ]

    produced: list[Path] = []
    with tempfile.TemporaryDirectory(prefix="vw_clone_demo_") as td:
        tdir = Path(td)
        for filename, preset, exag, cfg, dramatic_stop, phrases, title in demos:
            dest = out_dir / filename
            print(f"Clonando em {len(phrases)} frases: {filename} ({preset})...")
            segments: list[tuple[Path, float]] = []
            for idx, (phrase, pause_s) in enumerate(phrases):
                raw_wav = tdir / f"{filename}.seg{idx}.raw.wav"
                _generate_cloned_wav(
                    model,
                    text=phrase,
                    ref_wav=ref_wav,
                    out_wav=raw_wav,
                    exaggeration=exag,
                    cfg_weight=cfg,
                )
                segments.append((raw_wav, pause_s))
            master_vinheta_segments(
                ffmpeg_exe=ffmpeg_exe,
                segments=segments,
                preset_key=preset,
                out_mp3=dest,
                dramatic_stop_before_last=dramatic_stop,
                title=title,
                artist="ViceWaves Clone Studio",
            )
            produced.append(dest)
            print(f"[OK] {dest}")
    return produced


def main() -> int:
    parser = argparse.ArgumentParser(description="ViceWaves GPU Voice Cloner")
    parser.add_argument("--list-mics", action="store_true", help="Lista microfones detectados")
    parser.add_argument("--record", action="store_true", help="Grava amostra de voz no Fifine")
    parser.add_argument(
        "--seconds",
        type=float,
        default=0.0,
        help="Duracao fixa em s (0 = ilimitado ate voce apertar ENTER)",
    )
    parser.add_argument("--demo-clone", action="store_true", help="Gera 3 vinhetas piloto clonadas")
    parser.add_argument("--say", type=str, help="Texto PT-BR (use || entre frases para criar pausas)")
    parser.add_argument("--ref", type=Path, default=TOOLS_DIR / "minha_voz_ref.wav", help="WAV/MP3 de referencia da sua voz")
    parser.add_argument("--preset", type=str, default="cdr2000", help="Preset da estacao")
    parser.add_argument("--out", type=Path, help="Arquivo de saida (.wav no --record, .mp3 no --say)")
    parser.add_argument("--out-dir", type=Path, default=DEFAULT_PREVIEW_CLONE_DIR, help="Pasta de saida no --demo-clone")
    parser.add_argument("--exaggeration", type=float, default=0.50, help="Expressividade (0.2 calmo .. 0.75 animado)")
    parser.add_argument("--cfg", type=float, default=0.32, help="Ritmo/aderencia (0.28..0.38 mais calmo e humano)")
    parser.add_argument("--dramatic-stop", action="store_true", help="Pausa dramatica na batida antes da ultima frase")
    parser.add_argument("--title", type=str, default=None, help="Titulo ID3 opcional")
    args = parser.parse_args()

    if args.list_mics:
        sel_idx, sel_label = find_fifine_input_device()
        for idx, name, ha in list_input_devices():
            mark = "*" if idx == sel_idx else " "
            print(f" {mark} [{idx}] {name} ({ha})")
        print(f"\nSelecionado automaticamente: {sel_label}")
        return 0

    if args.record:
        target = args.out or (TOOLS_DIR / "minha_voz_ref.wav")
        record_voice_sample(target, seconds=args.seconds)
        return 0

    if args.demo_clone:
        cmd_demo_clone(args.ref, args.out_dir)
        return 0

    if args.say:
        if not args.out:
            parser.error("--say requer --out caminho/da/vinheta.mp3")
        cmd_say(
            text=args.say,
            ref_wav=args.ref,
            preset_key=args.preset,
            out_mp3=args.out,
            exaggeration=args.exaggeration,
            cfg_weight=args.cfg,
            title=args.title,
            dramatic_stop=args.dramatic_stop,
        )
        return 0

    parser.print_help()
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
