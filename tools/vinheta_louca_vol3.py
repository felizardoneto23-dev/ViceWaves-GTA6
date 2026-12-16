"""ViceWaves — Vinhetas Malucas Vol. 3 (14 Formatos Variados, 20+ SFX & Músicas Reais).

Combina 23 personas PT-BR (incluindo vozes graves corrigidas, narrador de documentário,
vendedor de TV, letras miúdas 2x, vilão de anime e o efeito intencional `esquilo_turbo`),
mais de 20 efeitos Foley/comédia inéditos e trechos reais das músicas de cada estação.
"""

from __future__ import annotations

import argparse
import asyncio
import dataclasses
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import vinheta_louca as vl  # noqa: E402
from vinheta_formatos import (  # noqa: E402
    EXTRA_PERSONAS,
    _synth_acoustic_strum,
    _synth_blinker,
    _synth_camera_flash,
    _synth_dial_click,
    _synth_engine_rev,
    _synth_gps_chime,
    _synth_harp_sweep,
    _synth_helicopter_rotor,
    _synth_tire_screech,
    _synth_walkie_beep,
    _synth_zap_ping,
)
from vinheta_louca import (  # noqa: E402
    STATIONS_ROOT,
    CrazySpotSpec,
    VoiceCue,
    VoicePersona,
    _apply_hook_doubler,
    _apply_stutter_chop,
    _apply_tail_pingpong_echo,
    _apply_tape_stop_voice,
    _load_audio_clip,
    _load_laugh,
    _pan_stereo,
    _synth_airhorn,
    _synth_cartoon_boing,
    _synth_dialup_modem,
    _synth_dubstep_wobble,
    _synth_gym_whistle,
    _synth_laser_zap,
    _synth_phone_ring,
    _synth_radio_tuning,
    _synth_record_scratch,
    _synth_siren_whoop,
    _tts_edge_to_mp3,
)
from vinheta_studio import (  # noqa: E402
    SR,
    _butter_bandpass,
    _butter_highpass,
    _butter_lowpass,
    _encode_mix_to_mp3,
    _env_fade,
    _place,
    _read_wav_float32,
    _sidechain_duck_envelope,
    _stereo_plate_reverb,
    _stereo_widen,
    _synth_bassline,
    _synth_chime,
    _synth_chord_progression,
    _synth_distant_thunder,
    _synth_drum_groove,
    _synth_reverse_cymbal,
    _synth_riser,
    _synth_sub_drop,
    _synth_tape_rewind,
    _trim_voice_tail,
    _write_wav_float32,
    find_ffmpeg_pair,
)

_EXTRA_PHONETIC_RULES: tuple[tuple[re.Pattern[str], str], ...] = (
    (re.compile(r"\bAnime\s+FM\b", re.IGNORECASE), "Aníme Éfe Eme"),
    (re.compile(r"\banime\b", re.IGNORECASE), "aníme"),
    (re.compile(r"\bisekai\b", re.IGNORECASE), "isecái"),
    (re.compile(r"\bshonen\b", re.IGNORECASE), "shônen"),
    (re.compile(r"\bfiller\b", re.IGNORECASE), "fíler"),
    (re.compile(r"\botaku\b", re.IGNORECASE), "otáku"),
    (re.compile(r"\bwhey\b", re.IGNORECASE), "uêi"),
    (re.compile(r"\bafterhours\b", re.IGNORECASE), "áfter áuers"),
    (re.compile(r"\bMSN\b", re.IGNORECASE), "Eme Ésse Êne"),
    (re.compile(r"\bVHS\b", re.IGNORECASE), "Vê Agá Ésse"),
    (re.compile(r"\bBPM\b", re.IGNORECASE), "Bê Pê Eme"),
    (re.compile(r"\bNASA\b", re.IGNORECASE), "Náza"),
    (re.compile(r"\bOVNI\b", re.IGNORECASE), "óvni"),
    (re.compile(r"\bMPB\b", re.IGNORECASE), "Eme Pê Bê"),
    (re.compile(r"\bEDM\b", re.IGNORECASE), "Ê Dê Eme"),
    (re.compile(r"\bVIP\b", re.IGNORECASE), "Vípi"),
    (re.compile(r"\bDJ\b", re.IGNORECASE), "Dê Jota"),
    (re.compile(r"\blofi\b|\blo-fi\b", re.IGNORECASE), "lôu fái"),
    (re.compile(r"\bset\b", re.IGNORECASE), "séti"),
    (re.compile(r"\bpix\b", re.IGNORECASE), "píquis"),
    (re.compile(r"\bstudio\b|\bestúdio\b", re.IGNORECASE), "estúdio"),
)
vl._PTBR_PHONETIC_RULES = vl._PTBR_PHONETIC_RULES + _EXTRA_PHONETIC_RULES

DEFAULT_MANIFEST_PATH = Path(
    r"C:\Users\feliz\.gemini\antigravity\brain\5165304c-5537-462a-b344-b9d2b4429caf\scratch\vol3_manifest.json"
)

VOL3_PERSONAS: dict[str, VoicePersona] = {
    **EXTRA_PERSONAS,
    "esquilo_turbo": VoicePersona(
        key="esquilo_turbo",
        voice="pt-BR-AntonioNeural",
        rate="+14%",
        pitch="+4Hz",
        ffmpeg_af=(
            "asetrate=48000*1.42,aresample=48000,atempo=0.92,"
            "highpass=f=180,equalizer=f=2400:t=q:w=1.2:g=3.0,"
            "acompressor=threshold=-14dB:ratio=4.5:attack=5:release=90:makeup=4.0,alimiter=limit=0.92"
        ),
    ),
    "vilao_anime": VoicePersona(
        key="vilao_anime",
        voice="pt-BR-AntonioNeural",
        rate="-8%",
        pitch="-6Hz",
        ffmpeg_af=(
            "highpass=f=60,asetrate=48000*0.79,aresample=48000,atempo=1.24,"
            "equalizer=f=110:t=q:w=1.0:g=5.0,aecho=0.8:0.7:35:0.35,"
            "acompressor=threshold=-15dB:ratio=4.5:attack=10:release=140:makeup=4.2,alimiter=limit=0.92"
        ),
    ),
    "locutor_am": VoicePersona(
        key="locutor_am",
        voice="pt-BR-AntonioNeural",
        rate="+10%",
        pitch="+1Hz",
        ffmpeg_af=(
            "highpass=f=380,lowpass=f=2600,equalizer=f=1400:t=q:w=1.1:g=4.5,"
            "acompressor=threshold=-14dB:ratio=5.0:attack=6:release=100:makeup=4.2,alimiter=limit=0.90"
        ),
    ),
    "narrador_doc": VoicePersona(
        key="narrador_doc",
        voice="pt-BR-AntonioNeural",
        rate="-10%",
        pitch="-3Hz",
        ffmpeg_af=(
            "highpass=f=75,equalizer=f=135:t=q:w=1.0:g=3.5,equalizer=f=4800:t=h:w=0.9:g=1.8,"
            "acompressor=threshold=-17dB:ratio=3.2:attack=12:release=150:makeup=3.2,alimiter=limit=0.90"
        ),
    ),
    "zap_audio": VoicePersona(
        key="zap_audio",
        voice="pt-BR-ThalitaMultilingualNeural",
        rate="+12%",
        pitch="+2Hz",
        ffmpeg_af=(
            "highpass=f=320,lowpass=f=3400,acrusher=bits=10:mode=log:aa=1,"
            "equalizer=f=1500:t=q:w=1.2:g=3.2,"
            "acompressor=threshold=-14dB:ratio=4.8:attack=6:release=95:makeup=4.0,alimiter=limit=0.90"
        ),
    ),
}

PERSONA_LABELS: dict[str, str] = {
    "hype_dj": "DJ Hype",
    "deboche_f": "Co-host Deboche",
    "calma_fake": "Locutora Calma",
    "trailer_deus": "Voz de Trailer (Grave)",
    "ouvinte_tel": "Ouvinte no Telefone",
    "maluco_mega": "Maluco no Megafone",
    "robo_aviso": "Robô de Bordo",
    "mae_brava": "Mãe Brava",
    "seguranca_vip": "Segurança VIP (Grave)",
    "personal_surtado": "Personal Surtado",
    "robo_gps": "GPS Surtado",
    "reporter_heli": "Repórter no Helicóptero",
    "vendedor_tv": "Vendedor de TV Pirata",
    "disclaimer_turbo": "Letras Miúdas 2x",
    "astrologa": "Astróloga Mística",
    "vozinha": "Vó no WhatsApp",
    "narrador_futebol": "Narrador Esportivo",
    "novela_drama": "Atriz de Novela",
    "esquilo_turbo": "Esquilo Turbo",
    "vilao_anime": "Vilão de Anime",
    "locutor_am": "Locutor Rádio AM",
    "narrador_doc": "Narrador Documentário",
    "zap_audio": "Áudio Vazado do Zap",
}

STYLE_LABELS: dict[str, str] = {
    "breaking_news": "Plantão Urgente",
    "gta_commercial": "Comercial Pirata",
    "cinema_trailer": "Trailer de Cinema",
    "doc_natureza": "Documentário Irônico",
    "zap_vazado": "Áudio do WhatsApp",
    "ring_battle": "Duelo no Ringue",
    "arcade_8bit": "Fliperama 8-Bit",
    "club_door_sweep": "Porta da Balada (Sweep)",
    "anime_katana_battle": "Batalha Katana Anime",
    "asmr_madrugada": "Clima ASMR / Madrugada",
    "standup_rimshot": "Comédia Stand-Up",
    "police_heli_chase": "Perseguição Helicóptero",
    "speed_radar_flyby": "Radar em Alta Velocidade",
    "vintage_vinyl_am": "Vinil & Rádio AM",
}


def _synth_vol3_persona_clip(
    ffmpeg_exe: str,
    text: str,
    persona_key: str,
    tmp_dir: Path,
    tag: str,
) -> np.ndarray:
    persona = VOL3_PERSONAS[persona_key]
    raw_mp3 = tmp_dir / f"{tag}.tts.mp3"
    proc_wav = tmp_dir / f"{tag}.proc.wav"
    asyncio.run(_tts_edge_to_mp3(text, persona, raw_mp3))
    cmd = [
        ffmpeg_exe,
        "-y",
        "-i",
        str(raw_mp3),
        "-ar",
        str(SR),
        "-ac",
        "2",
        "-af",
        f"silenceremove=start_periods=1:start_duration=0.02:start_threshold=-45dB,aresample={SR},{persona.ffmpeg_af}",
        "-c:a",
        "pcm_f32le",
        str(proc_wav),
    ]
    res = subprocess.run(cmd, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"FFmpeg falhou no personagem {persona_key}:\n{res.stderr}")
    arr = _trim_voice_tail(_read_wav_float32(proc_wav), min_hold_s=0.05)
    pk = float(np.max(np.abs(arr))) + 1e-6
    return (arr / pk * 0.85).astype(np.float32)


# ---------------------------------------------------------------------------
# Brand-New Foley & Comedy SFX Synthesizers (48 kHz Stereo float32)
# ---------------------------------------------------------------------------


def _synth_breaking_news(amp: float = 0.36) -> np.ndarray:
    """Urgent TV Plantão news brass/synth stinger + teletype clicks."""
    dur_s = 1.45
    n = int(dur_s * SR)
    out = np.zeros((n, 2), dtype=np.float32)
    notes = [(0.00, 587.33, 0.14), (0.15, 587.33, 0.14), (0.30, 880.0, 0.22), (0.55, 783.99, 0.16), (0.74, 1174.66, 0.55)]
    for t0, f, d in notes:
        ln = int(d * SR)
        t = np.linspace(0.0, d, ln, dtype=np.float64)
        brass = (
            np.sin(2.0 * np.pi * f * t)
            + 0.45 * np.sin(4.0 * np.pi * f * t)
            + 0.25 * np.sin(6.0 * np.pi * f * t)
        ) * np.minimum(1.0, t / 0.01) * np.exp(-t * 3.8)
        st = _stereo_widen(brass.astype(np.float32), spread_ms=5.0, width=0.6)
        _place(out, st * amp * 0.65, t0)
    rng = np.random.default_rng(777)
    for c in range(10):
        t0 = 0.78 + c * 0.055
        ln = int(0.018 * SR)
        click = _butter_highpass(rng.normal(0.0, 1.0, ln).astype(np.float32), 2500.0, order=2)
        click *= np.exp(-np.linspace(0.0, 0.018, ln) * 180.0).astype(np.float32)
        _place(out, np.stack([click, click], axis=1) * amp * 0.45, t0)
    return np.clip(_stereo_plate_reverb(out, wet=0.22)[:n], -0.95, 0.95).astype(np.float32)


def _synth_cash_register(amp: float = 0.40) -> np.ndarray:
    """Cash register drawer snap + bright KA-CHING! bell."""
    dur_s = 0.90
    n = int(dur_s * SR)
    out = np.zeros((n, 2), dtype=np.float32)
    rng = np.random.default_rng(2026)
    ln1 = int(0.09 * SR)
    t1 = np.linspace(0.0, 0.09, ln1, dtype=np.float64)
    drawer = _butter_bandpass(rng.normal(0.0, 1.0, ln1).astype(np.float32), 700.0, 4200.0, order=2) * np.exp(-t1 * 32.0).astype(np.float32)
    _place(out, _stereo_widen(drawer, 3.0, 0.4) * amp * 0.85, 0.0)
    ln2 = int(0.75 * SR)
    t2 = np.linspace(0.0, 0.75, ln2, dtype=np.float64)
    bell = (
        np.sin(2.0 * np.pi * 2349.32 * t2)
        + 0.55 * np.sin(2.0 * np.pi * 3520.0 * t2)
        + 0.30 * np.sin(2.0 * np.pi * 4698.64 * t2)
    ) * np.minimum(1.0, t2 / 0.004) * np.exp(-t2 * 5.2)
    _place(out, _stereo_widen(bell.astype(np.float32), 6.0, 0.7) * amp * 0.65, 0.12)
    return np.clip(out, -0.95, 0.95).astype(np.float32)


def _synth_car_horn(amp: float = 0.38) -> np.ndarray:
    """Dual-tone Brazilian car horn (BII-BIII!)."""
    dur_s = 0.65
    n = int(dur_s * SR)
    out = np.zeros((n, 2), dtype=np.float32)
    for t0, d in [(0.0, 0.14), (0.20, 0.36)]:
        ln = int(d * SR)
        t = np.linspace(0.0, d, ln, dtype=np.float64)
        h = (
            np.tanh(2.1 * (np.sin(2.0 * np.pi * 415.0 * t) + np.sin(2.0 * np.pi * 523.25 * t)))
        ) * _env_fade(ln, 0.01, 0.03)
        st = _stereo_widen(_butter_bandpass(h.astype(np.float32), 300.0, 3200.0, order=2), 5.0, 0.55)
        _place(out, st * amp * 0.65, t0)
    return _stereo_plate_reverb(out, wet=0.18)[:n]


def _synth_alarm_clock(amp: float = 0.34) -> np.ndarray:
    """Digital morning alarm BEEP-BEEP-BEEP-BEEP."""
    dur_s = 1.05
    n = int(dur_s * SR)
    out = np.zeros((n, 2), dtype=np.float32)
    for i in range(4):
        ln = int(0.11 * SR)
        t = np.linspace(0.0, 0.11, ln, dtype=np.float64)
        beep = (np.sin(2.0 * np.pi * 2200.0 * t) + 0.3 * np.sin(2.0 * np.pi * 6600.0 * t)) * _env_fade(ln, 0.004, 0.01)
        _place(out, _stereo_widen(beep.astype(np.float32), 2.5, 0.35) * amp * 0.60, i * 0.22)
    return np.clip(out, -0.95, 0.95).astype(np.float32)


def _synth_arcade_8bit(amp: float = 0.34) -> np.ndarray:
    """Classic square-wave coin pickup + ascending 8-bit power-up arpeggio."""
    dur_s = 1.15
    n = int(dur_s * SR)
    out = np.zeros((n, 2), dtype=np.float32)
    seq = [
        (0.00, 987.77, 0.09),
        (0.09, 1318.51, 0.24),
        (0.42, 523.25, 0.08),
        (0.50, 659.25, 0.08),
        (0.58, 783.99, 0.08),
        (0.66, 1046.50, 0.08),
        (0.74, 1318.51, 0.08),
        (0.82, 1567.98, 0.28),
    ]
    for t0, f, d in seq:
        ln = int(d * SR)
        t = np.linspace(0.0, d, ln, dtype=np.float64)
        sq = np.sign(np.sin(2.0 * np.pi * f * t)) * _env_fade(ln, 0.004, 0.025)
        sq_f = _butter_lowpass(sq.astype(np.float32), 5200.0, order=2)
        _place(out, _stereo_widen(sq_f, 4.0, 0.55) * amp * 0.48, t0)
    return np.clip(out, -0.95, 0.95).astype(np.float32)


def _synth_katana_slash(amp: float = 0.42) -> np.ndarray:
    """Sharp metallic anime katana draw SHING! + wind slice."""
    dur_s = 0.72
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    rng = np.random.default_rng(4242)
    whoosh = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 500.0, 5200.0, order=2) * np.exp(-((t - 0.14) / 0.08) ** 2).astype(np.float32)
    ring = (
        np.sin(2.0 * np.pi * 2960.0 * t)
        + 0.65 * np.sin(2.0 * np.pi * 4430.0 * t)
        + 0.40 * np.sin(2.0 * np.pi * 6120.0 * t)
    ) * np.exp(-np.maximum(0.0, t - 0.12) * 7.5) * (t >= 0.12) * np.minimum(1.0, np.maximum(0.0, t - 0.12) / 0.004)
    mono = (whoosh * 0.65 + ring.astype(np.float32) * 0.55)
    st = _stereo_widen(mono, spread_ms=7.0, width=0.75)
    pk = float(np.max(np.abs(st))) + 1e-6
    return _stereo_plate_reverb((st / pk * amp).astype(np.float32), wet=0.28)[:n]


def _synth_ki_charge(dur_s: float = 1.35, amp: float = 0.36) -> np.ndarray:
    """Rising anime Super-Saiyan power aura + crisp shockwave."""
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    rng = np.random.default_rng(9001)
    u = t / dur_s
    f = 130.0 * np.exp(u * 1.95)
    aura = np.tanh(1.8 * (np.sin(2.0 * np.pi * np.cumsum(f) / SR) + 0.5 * np.sin(4.0 * np.pi * np.cumsum(f) / SR)))
    wind = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 280.0, 4800.0, order=2) * (0.25 + 0.75 * u.astype(np.float32))
    mono = (aura.astype(np.float32) * 0.55 + wind * 0.55) * _env_fade(n, 0.05, 0.10)
    st = _stereo_widen(mono, spread_ms=8.0, width=0.75)
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


def _synth_heartbeat(beats: int = 3, amp: float = 0.44) -> np.ndarray:
    """Deep cinematic LUB-DUB tension heartbeat."""
    dur_s = beats * 0.85 + 0.2
    n = int(dur_s * SR)
    out = np.zeros((n, 2), dtype=np.float32)
    for b in range(beats):
        for offset, f0 in [(0.0, 72.0), (0.22, 62.0)]:
            ln = int(0.18 * SR)
            t = np.linspace(0.0, 0.18, ln, dtype=np.float64)
            thump = np.sin(2.0 * np.pi * (f0 - 22.0 * (t / 0.18)) * t) * np.minimum(1.0, t / 0.008) * np.exp(-t * 18.0)
            st = np.stack([thump, thump], axis=1).astype(np.float32) * amp
            _place(out, st, b * 0.85 + offset)
    return np.clip(out, -0.95, 0.95).astype(np.float32)


def _synth_crowd_cheer(dur_s: float = 2.0, amp: float = 0.30) -> np.ndarray:
    """Stereo cheering crowd / arena roar."""
    n = int(dur_s * SR)
    rng = np.random.default_rng(555)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    c_l = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 450.0, 4200.0, order=2)
    c_r = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 450.0, 4200.0, order=2)
    env = np.sin(np.pi * np.clip(t / dur_s, 0.0, 1.0)) ** 0.7
    st = np.stack([c_l, c_r], axis=1) * env[:, None].astype(np.float32)
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


def _synth_vinyl_crackle(dur_s: float = 4.0, amp: float = 0.18) -> np.ndarray:
    """Warm analog vinyl needle drop + sporadic crackle pops."""
    n = int(dur_s * SR)
    rng = np.random.default_rng(1984)
    hiss = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 700.0, 5500.0, order=1) * 0.18
    pops = (rng.random(n) > 0.9988).astype(np.float32) * rng.normal(0.0, 1.0, n).astype(np.float32)
    pops = _butter_highpass(pops, 1400.0, order=2) * 1.4
    st = _stereo_widen((hiss + pops) * _env_fade(n, 0.02, 0.25), spread_ms=5.0, width=0.55)
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


def _synth_earthquake_rumble(dur_s: float = 2.0, amp: float = 0.42) -> np.ndarray:
    """Sub-bass seismic tremor + rattling window-glass shimmer."""
    n = int(dur_s * SR)
    rng = np.random.default_rng(999)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    sub = _butter_lowpass(rng.normal(0.0, 1.0, n).astype(np.float32), 85.0, order=3) * 1.6
    rattle = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 1800.0, 4800.0, order=3) * (0.5 + 0.5 * np.sin(2.0 * np.pi * 17.0 * t)).astype(np.float32) * 0.45
    st = _stereo_widen((sub + rattle) * _env_fade(n, 0.08, 0.30), spread_ms=6.0, width=0.6)
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


def _synth_sad_trombone(amp: float = 0.36) -> np.ndarray:
    """Comedy wah-wah-wah-waaaah descending brass trombone."""
    dur_s = 1.65
    n = int(dur_s * SR)
    out = np.zeros((n, 2), dtype=np.float32)
    notes = [(0.00, 311.13, 0.28, False), (0.32, 293.66, 0.28, False), (0.64, 277.18, 0.28, False), (0.96, 261.63, 0.65, True)]
    for t0, f, d, slide in notes:
        ln = int(d * SR)
        t = np.linspace(0.0, d, ln, dtype=np.float64)
        f_inst = f - (24.0 * (t / d) + 5.0 * np.sin(2.0 * np.pi * 5.5 * t) if slide else 4.0 * np.sin(2.0 * np.pi * 6.0 * t))
        ph = 2.0 * np.pi * np.cumsum(f_inst) / SR
        brass = np.tanh(1.6 * (np.sin(ph) + 0.55 * np.sin(2.0 * ph) + 0.3 * np.sin(3.0 * ph))) * _env_fade(ln, 0.015, 0.06)
        _place(out, _stereo_widen(brass.astype(np.float32), 4.0, 0.45) * amp * 0.6, t0)
    return _stereo_plate_reverb(out, wet=0.22)[:n]


def _synth_rimshot(amp: float = 0.40) -> np.ndarray:
    """Classic stand-up comedy BA-DUM-TSS!"""
    dur_s = 0.85
    n = int(dur_s * SR)
    out = np.zeros((n, 2), dtype=np.float32)
    rng = np.random.default_rng(1234)
    for t0, f in [(0.0, 220.0), (0.14, 175.0)]:
        ln = int(0.11 * SR)
        t = np.linspace(0.0, 0.11, ln, dtype=np.float64)
        hit = np.sin(2.0 * np.pi * (f * np.exp(-t * 10.0)) * t) * np.exp(-t * 25.0)
        sn = _butter_bandpass(rng.normal(0.0, 1.0, ln).astype(np.float32), 900.0, 5000.0, order=2) * np.exp(-t * 28.0).astype(np.float32)
        _place(out, _stereo_widen(hit.astype(np.float32) * 0.7 + sn * 0.55, 3.0, 0.4) * amp, t0)
    ln_c = int(0.55 * SR)
    tc = np.linspace(0.0, 0.55, ln_c, dtype=np.float64)
    cym = _butter_highpass(rng.normal(0.0, 1.0, ln_c).astype(np.float32), 4200.0, order=2) * np.exp(-tc * 6.5).astype(np.float32)
    _place(out, _stereo_widen(cym, 7.0, 0.75) * amp * 0.75, 0.27)
    return np.clip(out, -0.95, 0.95).astype(np.float32)


def _synth_boxing_bell(rings: int = 3, amp: float = 0.38) -> np.ndarray:
    """Arena boxing ring bell DING-DING-DING!"""
    dur_s = rings * 0.24 + 0.65
    n = int(dur_s * SR)
    out = np.zeros((n, 2), dtype=np.float32)
    for r in range(rings):
        ln = int(0.65 * SR)
        t = np.linspace(0.0, 0.65, ln, dtype=np.float64)
        clang = (
            np.sin(2.0 * np.pi * 1180.0 * t)
            + 0.7 * np.sin(2.0 * np.pi * 2365.0 * t)
            + 0.45 * np.sin(2.0 * np.pi * 3540.0 * t)
        ) * np.minimum(1.0, t / 0.004) * np.exp(-t * 5.0)
        _place(out, _stereo_widen(clang.astype(np.float32), 5.0, 0.6) * amp * 0.55, r * 0.22)
    return _stereo_plate_reverb(out, wet=0.25)[:n]


def _synth_whip_crack(amp: float = 0.42) -> np.ndarray:
    """Comedic whip snap WHOOSH-CRACK!"""
    dur_s = 0.42
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    rng = np.random.default_rng(606)
    wh = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 450.0, 2600.0, order=2) * np.exp(-((t - 0.14) / 0.05) ** 2).astype(np.float32)
    cr = _butter_highpass(rng.normal(0.0, 1.0, n).astype(np.float32), 2000.0, order=2) * np.exp(-np.maximum(0.0, t - 0.20) * 42.0).astype(np.float32) * (t >= 0.20).astype(np.float32)
    st = _stereo_widen(wh * 0.55 + cr * 1.1, spread_ms=5.0, width=0.65)
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


def _synth_microwave_ding(amp: float = 0.36) -> np.ndarray:
    """Bright kitchen microwave DING! bell."""
    dur_s = 0.70
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    ding = (np.sin(2.0 * np.pi * 2093.0 * t) + 0.35 * np.sin(2.0 * np.pi * 4186.0 * t)) * np.minimum(1.0, t / 0.004) * np.exp(-t * 5.8)
    st = _stereo_widen(ding.astype(np.float32), spread_ms=4.0, width=0.5)
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


def _apply_filter_open_sweep(sig: np.ndarray, t_open: float, sweep_s: float = 0.70, cutoff_hz: float = 340.0) -> np.ndarray:
    """Simulates a club door or car window swinging open from muffled sub-thump to full clarity."""
    muffled = _butter_lowpass(sig, cutoff_hz, order=4)
    n = len(sig)
    i0 = max(0, min(n, int(t_open * SR)))
    i1 = max(i0 + 1, min(n, int((t_open + sweep_s) * SR)))
    alpha = np.zeros(n, dtype=np.float32)
    alpha[i0:i1] = np.linspace(0.0, 1.0, i1 - i0, dtype=np.float32)
    alpha[i1:] = 1.0
    return (muffled * (1.0 - alpha[:, None]) + sig * alpha[:, None]).astype(np.float32)


# ---------------------------------------------------------------------------
# Real Station Track Sampler
# ---------------------------------------------------------------------------


_STATION_TRACK_CACHE: dict[str, list[Path]] = {}
_TRACK_DUR_CACHE: dict[Path, float] = {}


def _sample_station_music(
    station_dir: str,
    seed_idx: int,
    dur_s: float,
    ffmpeg_exe: str,
    ffprobe_exe: str,
    amp: float = 0.44,
    fade_in: float = 0.12,
    fade_out: float = 0.35,
) -> np.ndarray | None:
    if station_dir == "08_Estudio_Talk":
        return None
    if station_dir not in _STATION_TRACK_CACHE:
        st_path = STATIONS_ROOT / station_dir
        _STATION_TRACK_CACHE[station_dir] = (
            sorted(p for p in st_path.iterdir() if p.is_file() and p.suffix.lower() == ".mp3")
            if st_path.is_dir()
            else []
        )
    tracks = _STATION_TRACK_CACHE[station_dir]
    if not tracks:
        return None
    pick = tracks[seed_idx % len(tracks)]
    if pick not in _TRACK_DUR_CACHE:
        try:
            res = subprocess.run(
                [ffprobe_exe, "-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1", str(pick)],
                capture_output=True,
                text=True,
                check=True,
            )
            _TRACK_DUR_CACHE[pick] = float(res.stdout.strip())
        except Exception:
            _TRACK_DUR_CACHE[pick] = 180.0
    total_dur = _TRACK_DUR_CACHE[pick]
    start_s = min(48.0, max(14.0, total_dur * 0.35)) if total_dur > dur_s + 20.0 else max(0.0, total_dur * 0.2)
    return _load_audio_clip(ffmpeg_exe, pick, start_s=start_s, dur_s=dur_s, amp=amp, fade_in=fade_in, fade_out=fade_out)


# ---------------------------------------------------------------------------
# 14 Distinct Radio Format Builders
# ---------------------------------------------------------------------------


def _build_vol3_bed(
    kind: str,
    station_dir: str,
    seed_idx: int,
    total_s: float,
    cue_spans: list[tuple[float, float]],
    ffmpeg_exe: str,
    ffprobe_exe: str,
) -> tuple[np.ndarray, np.ndarray]:
    total_n = int(total_s * SR)
    bed = np.zeros((total_n, 2), dtype=np.float32)
    sfx_top = np.zeros((total_n, 2), dtype=np.float32)

    def _put_laugh(fname: str, at_s: float, amp: float = 0.62, pan: float = 0.0) -> None:
        lg = _load_laugh(ffmpeg_exe, fname, amp=amp, pan=pan)
        if lg is not None:
            _place(sfx_top, lg, max(0.0, at_s))

    t0_end = cue_spans[0][1] if cue_spans else 2.0
    t1_end = cue_spans[1][1] if len(cue_spans) > 1 else t0_end + 2.0
    t_mid = cue_spans[2][0] - 0.12 if len(cue_spans) > 2 else t1_end + 0.05
    t_last = cue_spans[-1][0] if cue_spans else max(0.0, total_s - 2.0)

    def _place_station_music(start_at: float, amp: float = 0.44, sweep_open: bool = False) -> bool:
        dur = max(2.2, total_s - start_at - 0.08)
        clip = _sample_station_music(station_dir, seed_idx, dur, ffmpeg_exe, ffprobe_exe, amp=amp)
        if clip is None:
            return False
        if sweep_open:
            clip = _apply_filter_open_sweep(clip, t_open=max(0.4, t_mid - start_at), sweep_s=0.70, cutoff_hz=320.0)
        _place(bed, clip, max(0.0, start_at))
        return True

    if kind == "breaking_news":
        _place(bed, _synth_breaking_news(amp=0.40), 0.02)
        _place(bed, _synth_siren_whoop(0.45, amp=0.26), max(0.0, t0_end - 0.15))
        _place(bed, _synth_record_scratch(0.36, amp=0.50), max(0.0, t1_end - 0.05))
        if not _place_station_music(t_mid, amp=0.44):
            bed += _synth_drum_groove(total_s, t_mid, bpm=128.0, style="fm_rock", amp=0.27)
        _place(bed, _synth_sub_drop(0.95, 96.0, 34.0, amp=0.48), max(0.0, t_mid))
        _place(bed, _synth_laser_zap(0.30, amp=0.34), max(0.0, cue_spans[-1][1] - 0.08))

    elif kind == "gta_commercial":
        _place(bed, _synth_engine_rev(0.95, amp=0.32), 0.02)
        _place(bed, _synth_cash_register(amp=0.42), max(0.0, t0_end - 0.06))
        _place(bed, _synth_cartoon_boing(0.40, amp=0.36), max(0.0, t1_end - 0.05))
        _place(bed, _synth_airhorn((0.12, 0.26), gap_s=0.06, amp=0.34), max(0.0, t_mid - 0.35))
        if not _place_station_music(max(0.0, t_mid - 0.2), amp=0.42):
            bed += _synth_chord_progression(total_s, max(0.0, t_mid - 0.2), [[196.0, 246.94, 293.66], [220.0, 261.63, 329.63]], chord_dur_s=1.8, amp=0.25)
        _place(bed, _synth_cash_register(amp=0.38), max(0.0, t_last - 0.12))

    elif kind == "cinema_trailer":
        _place(bed, _synth_heartbeat(beats=3, amp=0.46), 0.05)
        _place(bed, _synth_earthquake_rumble(1.8, amp=0.36), 0.20)
        _place(bed, _synth_distant_thunder(total_n, 0.15, amp=0.22), 0.0)
        _place(bed, _synth_sad_trombone(amp=0.34), max(0.0, t0_end - 0.05))
        _place(bed, _synth_sub_drop(1.25, 94.0, 32.0, amp=0.58), max(0.0, t_mid))
        if not _place_station_music(t_mid, amp=0.45):
            bed += _synth_drum_groove(total_s, t_mid, bpm=132.0, style="club", amp=0.28)
        _place(bed, _synth_reverse_cymbal(0.45, amp=0.26), max(0.0, t_last - 0.45))

    elif kind == "doc_natureza":
        _place(bed, _synth_harp_sweep(1.35, amp=0.26), 0.02)
        _place(bed, _synth_blinker(clicks=4, interval_s=0.34, amp=0.26), max(0.0, t0_end - 0.45))
        _place(bed, _synth_car_horn(amp=0.34), max(0.0, t1_end - 0.06))
        _put_laugh("ele_risadinha.wav", t1_end + 0.08, amp=0.55, pan=-0.28)
        if not _place_station_music(t_mid, amp=0.42):
            chords = [[110.0, 164.81, 220.0, 277.18], [146.83, 220.0, 277.18, 329.63]]
            bed += _synth_chord_progression(total_s, max(0.0, t_mid), chords, chord_dur_s=2.4, amp=0.25, epiano=True)

    elif kind == "zap_vazado":
        _place(bed, _synth_zap_ping(amp=0.38), 0.02)
        _place(bed, _synth_phone_ring(rings=1, amp=0.24), 0.25)
        _place(bed, _synth_sad_trombone(amp=0.32), max(0.0, t0_end - 0.05))
        _put_laugh("ela_risada.wav", t1_end + 0.04, amp=0.60, pan=0.28)
        if not _place_station_music(t_mid, amp=0.43):
            _place(bed, _synth_acoustic_strum(max(2.0, total_s - t_mid), amp=0.26), max(0.0, t_mid))
        _place(bed, _synth_zap_ping(amp=0.30), max(0.0, cue_spans[-1][1] - 0.10))

    elif kind == "ring_battle":
        _place(bed, _synth_boxing_bell(rings=3, amp=0.40), 0.02)
        _place(bed, _synth_whip_crack(amp=0.42), max(0.0, t0_end - 0.05))
        _place(bed, _synth_crowd_cheer(1.8, amp=0.30), max(0.0, t1_end - 0.10))
        _place(bed, _synth_sub_drop(1.10, 98.0, 34.0, amp=0.54), max(0.0, t_mid))
        if not _place_station_music(t_mid, amp=0.45):
            bed += _synth_drum_groove(total_s, t_mid, bpm=132.0, style="baile", amp=0.29)
        _place(bed, _synth_boxing_bell(rings=1, amp=0.36), max(0.0, t_last - 0.08))

    elif kind == "arcade_8bit":
        _place(bed, _synth_arcade_8bit(amp=0.38), 0.02)
        _place(bed, _synth_laser_zap(0.30, amp=0.36), max(0.0, t0_end - 0.05))
        _place(bed, _synth_record_scratch(0.36, amp=0.50), max(0.0, t1_end - 0.05))
        _put_laugh("ele_gargalhada.wav", t1_end + 0.05, amp=0.60, pan=-0.26)
        if not _place_station_music(t_mid, amp=0.44):
            bed += _synth_drum_groove(total_s, t_mid, bpm=126.0, style="80s", amp=0.28)
        _place(bed, _synth_arcade_8bit(amp=0.28), max(0.0, t_last - 0.10))

    elif kind == "club_door_sweep":
        # Real song starts muffled outside the VIP door (0.05s), then filter-sweeps wide open at t_mid!
        if not _place_station_music(0.05, amp=0.47, sweep_open=True):
            chords = [[164.81, 246.94, 329.63, 392.0], [196.0, 261.63, 329.63, 493.88]]
            bed += _synth_chord_progression(total_s, 0.05, chords, chord_dur_s=1.9, amp=0.28)
        _place(bed, _synth_riser(0.60, 280.0, 7600.0, amp=0.32), max(0.0, t_mid - 0.55))
        _place(bed, _synth_crowd_cheer(1.6, amp=0.28), max(0.0, t_mid))
        _place(bed, _synth_airhorn((0.14, 0.30), gap_s=0.06, amp=0.34), max(0.0, cue_spans[-1][1] - 0.12))

    elif kind == "anime_katana_battle":
        _place(bed, _synth_ki_charge(min(2.2, max(1.0, t0_end)), amp=0.34), 0.02)
        _place(bed, _synth_katana_slash(amp=0.46), max(0.0, t0_end - 0.06))
        _place(bed, _synth_chime(max(0.1, t_mid), total_n, [523.25, 659.25, 783.99, 1046.50], amp=0.20), 0.0)
        _place(bed, _synth_sub_drop(1.10, 102.0, 36.0, amp=0.56), max(0.0, t_mid))
        if not _place_station_music(t_mid, amp=0.45):
            bed += _synth_drum_groove(total_s, t_mid, bpm=150.0, style="fm_rock", amp=0.29)
        _place(bed, _synth_katana_slash(amp=0.40), max(0.0, t_last - 0.12))

    elif kind == "asmr_madrugada":
        rng = np.random.default_rng(313)
        rain_l = _butter_bandpass(rng.normal(0.0, 1.0, total_n).astype(np.float32), 260.0, 3900.0, order=2)
        rain_r = _butter_bandpass(rng.normal(0.0, 1.0, total_n).astype(np.float32), 260.0, 3900.0, order=2)
        rain = np.stack([rain_l, rain_r], axis=1)
        bed += rain / (float(np.max(np.abs(rain))) + 1e-6) * 0.12
        bed += _synth_vinyl_crackle(total_s, amp=0.14)[:total_n]
        bed += _synth_distant_thunder(total_n, 0.20, amp=0.20)
        _place_station_music(0.10, amp=0.38)
        if station_dir == "01_CDR_2000":
            _place(bed, _synth_alarm_clock(amp=0.34), max(0.0, t0_end - 0.08))
        else:
            _place(bed, _synth_microwave_ding(amp=0.36), max(0.0, t0_end - 0.05))
        _put_laugh("ele_risadinha.wav", t1_end + 0.04, amp=0.56, pan=-0.25)

    elif kind == "standup_rimshot":
        _place(bed, _synth_vinyl_crackle(min(3.5, total_s), amp=0.14), 0.0)
        _place(bed, _synth_sad_trombone(amp=0.34), max(0.0, t0_end - 0.06))
        _place(bed, _synth_rimshot(amp=0.42), max(0.0, t1_end - 0.05))
        _put_laugh("ela_gargalhada.wav", t1_end + 0.18, amp=0.62, pan=0.28)
        _put_laugh("ele_gargalhada.wav", t1_end + 0.35, amp=0.60, pan=-0.28)
        if not _place_station_music(t_mid, amp=0.43):
            chords = [[110.0, 164.81, 220.0, 277.18], [146.83, 220.0, 277.18, 329.63]]
            bed += _synth_chord_progression(total_s, max(0.0, t_mid), chords, chord_dur_s=2.2, amp=0.26, epiano=True)

    elif kind == "police_heli_chase":
        _place(bed, _synth_helicopter_rotor(min(total_s, 11.0), amp=0.20), 0.0)
        _place(bed, _synth_walkie_beep(amp=0.36), 0.04)
        _place(bed, _synth_siren_whoop(0.55, amp=0.28), max(0.0, t0_end - 0.25))
        _place(bed, _synth_tire_screech(0.65, amp=0.36), max(0.0, t1_end - 0.12))
        _place(bed, _synth_walkie_beep(amp=0.32), max(0.0, t_mid - 0.10))
        if not _place_station_music(t_mid, amp=0.45):
            bed += _synth_drum_groove(total_s, t_mid, bpm=132.0, style="baile", amp=0.30)

    elif kind == "speed_radar_flyby":
        _place(bed, _synth_engine_rev(0.95, amp=0.34), 0.02)
        _place(bed, _synth_camera_flash(amp=0.44), max(0.0, t0_end - 0.20))
        _place(bed, _synth_tire_screech(0.55, amp=0.34), max(0.0, t1_end - 0.08))
        _place(bed, _synth_car_horn(amp=0.34), max(0.0, t_mid - 0.30))
        _place(bed, _synth_sub_drop(1.15, 96.0, 32.0, amp=0.56), max(0.0, t_mid))
        if not _place_station_music(t_mid, amp=0.45):
            bed += _synth_dubstep_wobble(max(1.0, total_s - t_mid), f_bass=55.0, bpm=140.0, amp=0.38)[: max(0, total_n - int(t_mid * SR))]

    elif kind == "vintage_vinyl_am":
        _place(bed, _synth_tape_rewind(0.50, amp=0.34), 0.0)
        _place(bed, _synth_dial_click(amp=0.42), max(0.0, t0_end - 0.04))
        _place(bed, _synth_radio_tuning(0.55, amp=0.30), max(0.0, t1_end - 0.15))
        _place(bed, _synth_vinyl_crackle(max(2.0, total_s - 0.3), amp=0.16), 0.30)
        _put_laugh("ela_risada.wav", t1_end + 0.06, amp=0.58, pan=0.26)
        if not _place_station_music(t_mid, amp=0.44):
            bed += _synth_chord_progression(total_s, max(0.0, t_mid), [[146.83, 220.0, 261.63], [174.61, 233.08, 293.66]], chord_dur_s=2.0, amp=0.26)

    else:
        raise ValueError(f"Formato desconhecido: {kind}")

    return np.clip(bed, -0.95, 0.95).astype(np.float32), np.clip(sfx_top, -0.95, 0.95).astype(np.float32)


def render_vol3_spot(ffmpeg_exe: str, ffprobe_exe: str, spec: CrazySpotSpec, station_dir: str, seed_idx: int, out_dir: Path) -> Path:
    out_dir.mkdir(parents=True, exist_ok=True)
    dest = out_dir / spec.filename
    with tempfile.TemporaryDirectory(prefix="vw_vol3_") as td:
        tdir = Path(td)
        clips: list[np.ndarray] = []
        for idx, cue in enumerate(spec.cues):
            clip = _synth_vol3_persona_clip(ffmpeg_exe, cue.text, cue.persona, tdir, f"cue{idx}")
            if cue.stutter:
                clip = _apply_stutter_chop(clip, chop_ms=110.0, repeats=3)
            if cue.tape_stop_end:
                clip = _apply_tape_stop_voice(clip, tail_s=0.34)
            if abs(cue.pan) > 0.01:
                clip = _pan_stereo(clip, cue.pan)
            if cue.hook_fx:
                clip = _apply_hook_doubler(clip, tail_s=1.35, mix=0.32)
                clip, _ = _apply_tail_pingpong_echo(clip, delay_ms=228.0, echo_mix=0.90)
            clips.append(clip)

        cursor_s = 0.0
        cue_spans: list[tuple[float, float]] = []
        for cue, clip in zip(spec.cues, clips):
            start_s = max(0.0, cursor_s + cue.gap_after_prev_s)
            end_s = start_s + len(clip) / SR
            cue_spans.append((start_s, end_s))
            cursor_s = end_s

        total_s = cursor_s + 1.45
        total_n = int(total_s * SR)

        bed, sfx_top = _build_vol3_bed(spec.bed_builder, station_dir, seed_idx, total_s, cue_spans, ffmpeg_exe, ffprobe_exe)
        bed = bed[:total_n]
        sfx_top = sfx_top[:total_n]

        voice_dry = sfx_top.copy()
        for clip, (start_s, _) in zip(clips, cue_spans):
            _place(voice_dry, clip, start_s)

        voice_wet = _stereo_plate_reverb(voice_dry, wet=0.20, predelay_ms=20.0)[:total_n]
        duck = _sidechain_duck_envelope(voice_wet, duck_floor=0.38)
        bed *= duck[:, None]
        bed *= _env_fade(total_n, attack_s=0.015, release_s=0.60)[:, None]

        v_peak = float(np.max(np.abs(voice_wet))) + 1e-6
        voice_norm = voice_wet / v_peak * 0.85
        mixed = np.tanh((voice_norm + bed * 0.90) * 0.94).astype(np.float32)

        mix_wav = tdir / "mix.wav"
        _write_wav_float32(mix_wav, mixed)
        _encode_mix_to_mp3(
            ffmpeg_exe=ffmpeg_exe,
            mix_wav=mix_wav,
            out_mp3=dest,
            title=spec.title,
            artist=spec.artist,
        )
    return dest


@dataclasses.dataclass(frozen=True)
class StationSpotSpec:
    station_dir: str
    station_label: str
    spot: CrazySpotSpec


VOL3_SPOTS: list[StationSpotSpec] = [
    # --- 01_CDR_2000 (4 formatos distintos) ---
    StationSpotSpec(
        "01_CDR_2000",
        "CDR 2000",
        CrazySpotSpec(
            filename="geral_lan_house_corujao.mp3",
            title="Lan House Corujao - CDR 2000",
            artist="ViceWaves Radio Show",
            bed_builder="arcade_8bit",
            cues=[
                VoiceCue("Atenção corujão da lan house, acabou o tempo do computador sete...", "calma_fake", 0.45, tape_stop_end=True),
                VoiceCue("QUE TEMPO O QUÊ! Tão mandando treme-tela no MSN enquanto o som estoura!", "maluco_mega", 0.18, stutter=True, pan=-0.25),
                VoiceCue("Saudade de gravar quarenta sucessos num CD riscado, né?", "deboche_f", 0.42, pan=0.28),
                VoiceCue("CDR Dois Mil! Só clássico que sobreviveu ao Kazaa!", "esquilo_turbo", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "01_CDR_2000",
        "CDR 2000",
        CrazySpotSpec(
            filename="geral_pendrive_do_primo.mp3",
            title="Pendrive do Primo - CDR 2000",
            artist="ViceWaves Radio Show",
            bed_builder="gta_commercial",
            cues=[
                VoiceCue("CHEGOU O PENDRIVE DO PRIMO! Duzentas faixas por dez reais na rodoviária!", "vendedor_tv", 0.35),
                VoiceCue("Cento e noventa são vírus, mas as dez que tocam são pedrada garantida!", "deboche_f", 0.25, pan=0.30),
                VoiceCue("Nossos advogados não se responsabilizam por tela azul, perda de dados ou vício em nostalgia.", "disclaimer_turbo", 0.35),
                VoiceCue("CDR Dois Mil! Zero vírus, cem por cento clássico!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "01_CDR_2000",
        "CDR 2000",
        CrazySpotSpec(
            filename="geral_toque_polifonico.mp3",
            title="Toque Polifonico - CDR 2000",
            artist="ViceWaves Radio Show",
            bed_builder="zap_vazado",
            cues=[
                VoiceCue("Menino, desliga esse toque polifônico no meio do ônibus que tá todo mundo olhando!", "mae_brava", 0.40, pan=-0.30),
                VoiceCue("Num é celular não, mãe! É o som do rádio voltando pros anos dois mil!", "zap_audio", 0.22, pan=0.30),
                VoiceCue("Ah, se for CDR Dois Mil então pode aumentar o volume!", "mae_brava", 0.42, pan=-0.20),
                VoiceCue("Até a sua mãe aprova! CDR Dois Mil na pista!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "01_CDR_2000",
        "CDR 2000",
        CrazySpotSpec(
            filename="manha_cafe_sem_acucar.mp3",
            title="Cafe Sem Acucar - CDR 2000",
            artist="ViceWaves Radio Show",
            bed_builder="asmr_madrugada",
            cues=[
                VoiceCue("Sete da manhã... despertador tocou cinco vezes e o café acabou sem açúcar...", "calma_fake", 0.55, tape_stop_end=True),
                VoiceCue("ACORDA, GUERREIRO! Deixa a tristeza pro trânsito!", "personal_surtado", 0.22, stutter=True, pan=0.25),
                VoiceCue("Bota o som no talo que a CDR Dois Mil resolve o mau humor!", "deboche_f", 0.42, pan=-0.25),
                VoiceCue("Bom dia Vice City! CDR Dois Mil ligando o seu motor!", "hype_dj", 0.44, hook_fx=True),
            ],
        ),
    ),
    # --- 02_Rewind_80_90 (4 formatos distintos) ---
    StationSpotSpec(
        "02_Rewind_80_90",
        "Rewind 80/90",
        CrazySpotSpec(
            filename="geral_fita_enrolada_bic.mp3",
            title="Caneta Bic na Fita - Rewind 80/90",
            artist="ViceWaves Radio Show",
            bed_builder="vintage_vinyl_am",
            cues=[
                VoiceCue("Atenção ouvintes AM, a fita cassete desenrolou inteira dentro do painel!", "locutor_am", 0.45),
                VoiceCue("Calma! Passa uma caneta Bic azul pro estagiário girar rapidinho!", "deboche_f", 0.22, pan=0.32),
                VoiceCue("Gira, gira, gira... salvamos a música antes da guitarra entrar!", "ouvinte_tel", 0.42, pan=-0.28),
                VoiceCue("Rewind Oitenta e Noventa! Onde até o defeito vira clássico!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "02_Rewind_80_90",
        "Rewind 80/90",
        CrazySpotSpec(
            filename="geral_mullet_no_espelho.mp3",
            title="Mullet no Espelho - Rewind 80/90",
            artist="ViceWaves Radio Show",
            bed_builder="cinema_trailer",
            cues=[
                VoiceCue("Em um mundo dominado por cortes modernos... um herói resiste no espelho...", "trailer_deus", 0.45, tape_stop_end=True),
                VoiceCue("Para de passar gel nesse cabelo mullet, amigo, você não é vocalista oitentista!", "deboche_f", 0.24, pan=0.30),
                VoiceCue("Deixa o cara brilhar! Com essa trilha até ombreira funciona!", "hype_dj", 0.42, pan=-0.20),
                VoiceCue("Sobe o sintetizador! Rewind Oitenta e Noventa!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "02_Rewind_80_90",
        "Rewind 80/90",
        CrazySpotSpec(
            filename="geral_fliperama_sem_ficha.mp3",
            title="Fliperama Sem Ficha - Rewind 80/90",
            artist="ViceWaves Radio Show",
            bed_builder="arcade_8bit",
            cues=[
                VoiceCue("Gastei todo o dinheiro do pão nas fichas tentando zerar na última vida...", "ouvinte_tel", 0.45, pan=-0.30),
                VoiceCue("E quando voltar pra casa de mão abanando, explica como pra sua mãe?", "deboche_f", 0.22, pan=0.32),
                VoiceCue("FUGI PRA ESSA RÁDIO PORQUE AQUI TEM FICHAS INFINITAS!", "esquilo_turbo", 0.35),
                VoiceCue("Rewind Oitenta e Noventa! Aperte start e acelera!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "02_Rewind_80_90",
        "Rewind 80/90",
        CrazySpotSpec(
            filename="noite_locadora_multa.mp3",
            title="Multa da Locadora - Rewind 80/90",
            artist="ViceWaves Radio Show",
            bed_builder="breaking_news",
            cues=[
                VoiceCue("Plantão noturno! Consta uma multa de mil novecentos e noventa e quatro por fita não rebobinada!", "robo_aviso", 0.55),
                VoiceCue("Juro que eu achei que ninguém fosse cobrar depois de trinta anos!", "ouvinte_tel", 0.22, pan=-0.30),
                VoiceCue("Pagou em nostalgia! Agora relaxa e curte o som retrô na madrugada!", "deboche_f", 0.42, pan=0.25),
                VoiceCue("Rewind Oitenta e Noventa! O passado nunca sai de moda!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    # --- 03_SubZero_140 (4 formatos distintos) ---
    StationSpotSpec(
        "03_SubZero_140",
        "SubZero 140",
        CrazySpotSpec(
            filename="geral_tremor_na_janela.mp3",
            title="Tremor na Janela - SubZero 140",
            artist="ViceWaves Radio Show",
            bed_builder="cinema_trailer",
            cues=[
                VoiceCue("Alerta sísmico... todas as janelas da avenida acabam de entrar em ressonância...", "trailer_deus", 0.45),
                VoiceCue("É terremoto nada! É o sub-grave da SubZero batendo no máximo!", "maluco_mega", 0.20, stutter=True, pan=-0.24),
                VoiceCue("Se o retrovisor não estiver tremendo, ainda dá pra aumentar mais!", "deboche_f", 0.42, pan=0.30),
                VoiceCue("SubZero Cento e Quarenta! O grave que derruba reboco!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "03_SubZero_140",
        "SubZero 140",
        CrazySpotSpec(
            filename="geral_amortecedor_chorando.mp3",
            title="Amortecedor Chorando - SubZero 140",
            artist="ViceWaves Radio Show",
            bed_builder="gta_commercial",
            cues=[
                VoiceCue("OFICINA DO SOM PESADO! Trezentos quilos de alto-falante no porta-malas!", "vendedor_tv", 0.40),
                VoiceCue("O carro arrasta no quebra-mola, mas não tiro minha caixa nem a pau!", "ouvinte_tel", 0.22, pan=-0.30),
                VoiceCue("Não garantimos molas, para-choques, vidros traseiros ou amizade com o mecânico.", "disclaimer_turbo", 0.35),
                VoiceCue("SubZero Cento e Quarenta! Pressão sonora máxima!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "03_SubZero_140",
        "SubZero 140",
        CrazySpotSpec(
            filename="velocidade_teleporte_turbo.mp3",
            title="Teleporte Turbo - SubZero 140",
            artist="ViceWaves Radio Show",
            bed_builder="speed_radar_flyby",
            cues=[
                VoiceCue("LÁ VEM ELE NA PISTA! PASSOU PELO RADAR TÃO RÁPIDO QUE A FOTO DERRETEU!", "narrador_futebol", 0.42),
                VoiceCue("Eu nem acelerei tanto assim, foi o drop que jogou o carro pra frente!", "ouvinte_tel", 0.20, pan=-0.30),
                VoiceCue("MODO DOBRA ESPACIAL ATIVADO! SEGURA ESSE VOLANTE!", "esquilo_turbo", 0.35),
                VoiceCue("SubZero Cento e Quarenta! Velocidade da luz!", "trailer_deus", 0.40, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "03_SubZero_140",
        "SubZero 140",
        CrazySpotSpec(
            filename="geral_vizinho_chamou_nasa.mp3",
            title="Vizinho Chamou a NASA - SubZero 140",
            artist="ViceWaves Radio Show",
            bed_builder="breaking_news",
            cues=[
                VoiceCue("Plantão espacial! Morador ligou relatando um disco voador piscando azul na garagem!", "reporter_heli", 0.50),
                VoiceCue("Senhor, isso não é um OVNI... é o vizinho testando o módulo novo!", "deboche_f", 0.22, pan=0.28),
                VoiceCue("Avisa pra ele baixar um segundo ou o portão vai decolar!", "maluco_mega", 0.38, stutter=True),
                VoiceCue("SubZero Cento e Quarenta! Som de outro planeta!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    # --- 04_Afterhours (4 formatos distintos) ---
    StationSpotSpec(
        "04_Afterhours",
        "Afterhours",
        CrazySpotSpec(
            filename="geral_after_na_padaria.mp3",
            title="After na Padaria - Afterhours",
            artist="ViceWaves Radio Show",
            bed_builder="doc_natureza",
            cues=[
                VoiceCue("Seis e meia da manhã. Observamos aqui o raro espécime pós-balada na fila do pão francês...", "narrador_doc", 0.45),
                VoiceCue("Shhh! Esse barulho da cafeteira entrou perfeito no compasso da batida!", "ouvinte_tel", 0.22, pan=-0.28),
                VoiceCue("Pede um café duplo e não tira o fone que a jornada ainda não acabou!", "deboche_f", 0.42, pan=0.28),
                VoiceCue("Afterhours! O set infinito de Vice City!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "04_Afterhours",
        "Afterhours",
        CrazySpotSpec(
            filename="noite_oculos_no_escuro.mp3",
            title="Oculos no Escuro - Afterhours",
            artist="ViceWaves Radio Show",
            bed_builder="standup_rimshot",
            cues=[
                VoiceCue("Pergunta sincera: são duas da madrugada... precisa mesmo usar óculos escuros no carro?", "deboche_f", 0.42, tape_stop_end=True),
                VoiceCue("Não é pra esconder o sono não, é que esse grave brilha demais!", "ouvinte_tel", 0.22, pan=-0.30),
                VoiceCue("Estilo acima da visão noturna! Deixa os faróis ligados e vai!", "hype_dj", 0.45, pan=0.22),
                VoiceCue("Afterhours! Madrugada de respeito!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "04_Afterhours",
        "Afterhours",
        CrazySpotSpec(
            filename="geral_uber_cinco_estrelas.mp3",
            title="Motorista Cinco Estrelas - Afterhours",
            artist="ViceWaves Radio Show",
            bed_builder="vintage_vinyl_am",
            cues=[
                VoiceCue("Boa noite passageiro. Aceita balinha, água gelada ou viagem espacial no rádio?", "calma_fake", 0.42, tape_stop_end=True),
                VoiceCue("Manda essa viagem espacial aí que a semana foi pesada!", "ouvinte_tel", 0.22, pan=-0.28),
                VoiceCue("Nota dez garantida antes mesmo de chegar na esquina!", "deboche_f", 0.42, pan=0.28),
                VoiceCue("Afterhours! Cinco estrelas até no congestionamento!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "04_Afterhours",
        "Afterhours",
        CrazySpotSpec(
            filename="geral_cafe_com_energetico.mp3",
            title="Cafe com Energetico - Afterhours",
            artist="ViceWaves Radio Show",
            bed_builder="club_door_sweep",
            cues=[
                VoiceCue("Boletim médico: o estagiário misturou café expresso dentro da lata de energético...", "robo_aviso", 0.40),
                VoiceCue("TÔ ESCUTANDO ATÉ AS CORES AGORA! SOLTA A PRÓXIMA TRANSIÇÃO!", "esquilo_turbo", 0.18, pan=-0.22),
                VoiceCue("Alguém tira a garrafa dele e deixa só a música cuidar da energia!", "deboche_f", 0.45, pan=0.28),
                VoiceCue("Afterhours! Energia pura sem receita médica!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    # --- 05_Brasilidades_FM (4 formatos distintos) ---
    StationSpotSpec(
        "05_Brasilidades_FM",
        "Brasilidades FM",
        CrazySpotSpec(
            filename="geral_chinelo_voando.mp3",
            title="Chinelo Voando - Brasilidades FM",
            artist="ViceWaves Radio Show",
            bed_builder="ring_battle",
            cues=[
                VoiceCue("Quem teve a audácia de baixar o volume quando começou meu samba favorito?!", "mae_brava", 0.42, pan=-0.28),
                VoiceCue("Abaixa a cabeça que a sandália tá mirando com teleguiado laser!", "deboche_f", 0.20, pan=0.28),
                VoiceCue("Já aumentei, mãe! Não atira não, pelo amor de Deus!", "ouvinte_tel", 0.42, pan=-0.26),
                VoiceCue("Brasilidades FM! Mexeu no volume, mexeu com a família!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "05_Brasilidades_FM",
        "Brasilidades FM",
        CrazySpotSpec(
            filename="geral_feira_do_pastel.mp3",
            title="Pastel e Caldo de Cana - Brasilidades FM",
            artist="ViceWaves Radio Show",
            bed_builder="gta_commercial",
            cues=[
                VoiceCue("OLHA O PASTEL DA FEIRA! Queijo, carne e esse groove brasileiro gostoso!", "vendedor_tv", 0.40, pan=-0.22),
                VoiceCue("Mas vem recheado de verdade ou só tem vento e promessa?", "deboche_f", 0.22, pan=0.30),
                VoiceCue("Quantidade de queijo sujeita à sorte do dia; caldo de cana recomendado pra engolir.", "disclaimer_turbo", 0.35),
                VoiceCue("Brasilidades FM! Trilha sonora cem por cento recheada!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "05_Brasilidades_FM",
        "Brasilidades FM",
        CrazySpotSpec(
            filename="geral_tio_do_pave.mp3",
            title="Tio do Pave - Brasilidades FM",
            artist="ViceWaves Radio Show",
            bed_builder="standup_rimshot",
            cues=[
                VoiceCue("Ô sobrinho, essa música boa aí... é pra ver ou pra ouvir?", "ouvinte_tel", 0.42, pan=-0.30),
                VoiceCue("Pelo amor de Deus, expulsa o tio do estúdio antes que ele fale do pavê!", "deboche_f", 0.22, pan=0.28),
                VoiceCue("Silêncio na mesa que o clássico brasileiro entrou no ar!", "trailer_deus", 0.48),
                VoiceCue("Brasilidades FM! Humor duvidoso, repertório impecável!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "05_Brasilidades_FM",
        "Brasilidades FM",
        CrazySpotSpec(
            filename="tarde_agua_de_coco.mp3",
            title="Tarde com Agua de Coco - Brasilidades FM",
            artist="ViceWaves Radio Show",
            bed_builder="doc_natureza",
            cues=[
                VoiceCue("Quatro da tarde, calor de rachar mamona e o motorista brasileiro contempla o sinal fechado...", "narrador_doc", 0.45),
                VoiceCue("Abre o vidro, bota o cotovelo na porta e finge que tá na praia!", "deboche_f", 0.22, pan=0.28),
                VoiceCue("Só faltou o coco gelado no porta-copos!", "ouvinte_tel", 0.42, pan=-0.28),
                VoiceCue("Brasilidades FM! A trilha oficial do nosso país!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    # --- 06_Baile_da_Rua (4 formatos distintos) ---
    StationSpotSpec(
        "06_Baile_da_Rua",
        "Baile da Rua",
        CrazySpotSpec(
            filename="geral_paredao_do_sindico.mp3",
            title="Paredao do Sindico - Baile da Rua",
            artist="ViceWaves Radio Show",
            bed_builder="ring_battle",
            cues=[
                VoiceCue("Senhores condôminos, de acordo com o artigo trezentos e dois do regulamento...", "calma_fake", 0.40, tape_stop_end=True),
                VoiceCue("RASGA ESSE LIVRO AÍ QUE O SÍNDICO TÁ DE GRAÇA!", "maluco_mega", 0.18, stutter=True),
                VoiceCue("Treme a garagem inteira porque o tamborzão chegou sem pedir licença!", "hype_dj", 0.42),
                VoiceCue("Reclama no grupo do prédio que a gente manda outra!", "deboche_f", 0.16, pan=0.35),
                VoiceCue("Baile da Rua! Respeita o grave!", "hype_dj", 0.44, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "06_Baile_da_Rua",
        "Baile da Rua",
        CrazySpotSpec(
            filename="geral_grave_que_abre_portao.mp3",
            title="Grave Abre Portao - Baile da Rua",
            artist="ViceWaves Radio Show",
            bed_builder="breaking_news",
            cues=[
                VoiceCue("Mano, passei na avenida com o som no vinte e abri três portões automáticos sem controle!", "ouvinte_tel", 0.50, pan=-0.30),
                VoiceCue("E disparou cinco alarmes de carro só na esquina da padaria!", "deboche_f", 0.22, pan=0.30),
                VoiceCue("Isso não é som automotivo, é terremoto portátil!", "hype_dj", 0.42),
                VoiceCue("Sobe o baile! Baile da Rua em Vice City!", "hype_dj", 0.44, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "06_Baile_da_Rua",
        "Baile da Rua",
        CrazySpotSpec(
            filename="policia_fuga_de_chinelo.mp3",
            title="Fuga Sintonizada - Baile da Rua",
            artist="ViceWaves Radio Show",
            bed_builder="police_heli_chase",
            cues=[
                VoiceCue("Aqui é do helicóptero! O carro suspeito reduziu a marcha bem no meio da fuga!", "reporter_heli", 0.45),
                VoiceCue("Desculpa aí, seu guarda, é que trocou de faixa pra minha preferida!", "ouvinte_tel", 0.22, pan=-0.30),
                VoiceCue("Até a equipe da reportagem tá balançando lá em cima no ritmo!", "deboche_f", 0.42, pan=0.28),
                VoiceCue("Acelera no grave! Baile da Rua!", "hype_dj", 0.44, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "06_Baile_da_Rua",
        "Baile da Rua",
        CrazySpotSpec(
            filename="geral_marmita_tremendo.mp3",
            title="Marmita Tremendo - Baile da Rua",
            artist="ViceWaves Radio Show",
            bed_builder="zap_vazado",
            cues=[
                VoiceCue("Cara, deixei minha marmita no banco do passageiro enquanto tocava o batidão...", "zap_audio", 0.40, pan=-0.25),
                VoiceCue("E AÍ?! O FEIJÃO MISTUROU SOZINHO COM O MACARRÃO!", "esquilo_turbo", 0.18),
                VoiceCue("Tecnologia de ponta! O grave já entrega o almoço mexido!", "deboche_f", 0.42, pan=0.32),
                VoiceCue("Baile da Rua! Puro peso!", "hype_dj", 0.44, hook_fx=True),
            ],
        ),
    ),
    # --- 07_Modo_Foco (4 formatos distintos) ---
    StationSpotSpec(
        "07_Modo_Foco",
        "Modo Foco",
        CrazySpotSpec(
            filename="geral_frango_de_academia.mp3",
            title="Celular no Supino - Modo Foco",
            artist="ViceWaves Radio Show",
            bed_builder="ring_battle",
            cues=[
                VoiceCue("Deixa eu responder só mais uma mensagem aqui sentado no banco do supino...", "ouvinte_tel", 0.42, pan=-0.30),
                VoiceCue("LARGA ESSE TELEFONE AGORA! ISSO AQUI É TREINO OU REUNIÃO DE CONDOMÍNIO?!", "personal_surtado", 0.20, stutter=True),
                VoiceCue("Bota o peso na barra e sente a pressão do beat!", "hype_dj", 0.42, pan=0.22),
                VoiceCue("Modo Foco! Sem desculpa!", "personal_surtado", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "07_Modo_Foco",
        "Modo Foco",
        CrazySpotSpec(
            filename="geral_whey_de_feijao.mp3",
            title="Pote de Feijao - Modo Foco",
            artist="ViceWaves Radio Show",
            bed_builder="standup_rimshot",
            cues=[
                VoiceCue("Peguei o pote de suplemento no freezer da minha mãe pra bater meu recorde!", "ouvinte_tel", 0.40, pan=-0.28),
                VoiceCue("Campeão... quando você abrir isso aí vai descobrir feijão congelado!", "deboche_f", 0.22, pan=0.30),
                VoiceCue("PROTEÍNA É PROTEÍNA! MANDA PRA DENTRO E VAMOS TREINAR!", "personal_surtado", 0.50, pan=-0.18),
                VoiceCue("Modo Foco! Foco absurdo!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "07_Modo_Foco",
        "Modo Foco",
        CrazySpotSpec(
            filename="geral_projeto_verao_atrasado.mp3",
            title="Projeto Verao Atrasado - Modo Foco",
            artist="ViceWaves Radio Show",
            bed_builder="gta_commercial",
            cues=[
                VoiceCue("Faltam cinco dias pro verão e seu último treino foi abrir a geladeira!", "vendedor_tv", 0.42),
                VoiceCue("CORRE! Ainda dá tempo de fazer cem séries antes de descer do carro!", "personal_surtado", 0.20, pan=0.26),
                VoiceCue("Milagres de última hora não incluem comer coxinha escondido no semáforo.", "disclaimer_turbo", 0.35),
                VoiceCue("Modo Foco! Disciplina máxima!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "07_Modo_Foco",
        "Modo Foco",
        CrazySpotSpec(
            filename="velocidade_esteira_turbinada.mp3",
            title="Esteira Turbinada - Modo Foco",
            artist="ViceWaves Radio Show",
            bed_builder="speed_radar_flyby",
            cues=[
                VoiceCue("OLHA A VELOCIDADE DESSE CARA! Ninguém corre assim nem na esteira nível vinte!", "narrador_futebol", 0.42),
                VoiceCue("É QUE A ADRENALINA DA MÚSICA ENTROU DIRETO NO ACELERADOR!", "personal_surtado", 0.20, stutter=True),
                VoiceCue("Respira, concentra e mantém o ritmo constante!", "deboche_f", 0.42, pan=0.25),
                VoiceCue("Modo Foco! Energia total!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    # --- 08_Estudio_Talk (3 formatos distintos) ---
    StationSpotSpec(
        "08_Estudio_Talk",
        "Estúdio Talk",
        CrazySpotSpec(
            filename="abertura_estagiario_sem_pauta.mp3",
            title="Estagiario Derrubou o Cafe - Estudio Talk",
            artist="ViceWaves Radio Show",
            bed_builder="breaking_news",
            cues=[
                VoiceCue("Urgente... o estagiário acaba de derrubar café na mesa de áudio antes de começar...", "trailer_deus", 0.55),
                VoiceCue("Calma que secou rápido com o pano da cozinha! Já estamos no ar?!", "ouvinte_tel", 0.22, pan=-0.26),
                VoiceCue("Tamo ao vivo desde o segundo um! Puxa a cadeira no Estúdio Talk!", "deboche_f", 0.44, pan=0.24, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "08_Estudio_Talk",
        "Estúdio Talk",
        CrazySpotSpec(
            filename="encerramento_microfone_ligado.mp3",
            title="Microfone Aberto - Estudio Talk",
            artist="ViceWaves Radio Show",
            bed_builder="standup_rimshot",
            cues=[
                VoiceCue("Ufa, desligaram meu microfone! Finalmente posso comer meu salgado em paz...", "calma_fake", 0.42),
                VoiceCue("Ô amigo... a luz vermelha do microfone ainda tá piscando pro país inteiro!", "deboche_f", 0.22, pan=0.28),
                VoiceCue("CORTAAA PRO PRÓXIMO EPISÓDIO ANTES QUE DÊ PROCESSO!", "esquilo_turbo", 0.45, pan=-0.22),
                VoiceCue("Estúdio Talk! Já vamos voltar!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "08_Estudio_Talk",
        "Estúdio Talk",
        CrazySpotSpec(
            filename="geral_teoria_da_pizzaria.mp3",
            title="Teoria da Pizzaria - Estudio Talk",
            artist="ViceWaves Radio Show",
            bed_builder="doc_natureza",
            cues=[
                VoiceCue("Investigação especial: por que toda pizzaria do bairro tem nome italiano inventado?", "narrador_doc", 0.45),
                VoiceCue("Porque Pizzaria do Zé não cobra cinquenta reais a mais na borda recheada!", "deboche_f", 0.22, pan=0.28),
                VoiceCue("Faz todo sentido econômico! Bora aprofundar essa tese agora!", "ouvinte_tel", 0.42, pan=-0.26),
                VoiceCue("Estúdio Talk! Papo sério sobre bobagem!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    # --- 09_Balada_VIP (4 formatos distintos) ---
    StationSpotSpec(
        "09_Balada_VIP",
        "Balada VIP",
        CrazySpotSpec(
            filename="geral_garrafa_com_pisca.mp3",
            title="Balde com Foguinho - Balada VIP",
            artist="ViceWaves Radio Show",
            bed_builder="club_door_sweep",
            cues=[
                VoiceCue("Atenção camarote! Sinalizadores e tapete vermelho pro cliente especial chegando!", "seguranca_vip", 0.42, pan=-0.24),
                VoiceCue("Caraca, tudo isso só porque eu comprei uma água com gás sem gelo?!", "ouvinte_tel", 0.22, pan=0.30),
                VoiceCue("Na pista VIP até hidratação tem show de pirotecnia!", "deboche_f", 0.42, pan=-0.20),
                VoiceCue("Balada VIP! O brilho nunca apaga!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "09_Balada_VIP",
        "Balada VIP",
        CrazySpotSpec(
            filename="geral_seguranca_do_chinelo.mp3",
            title="Chinelo com Meia na Porta - Balada VIP",
            artist="ViceWaves Radio Show",
            bed_builder="ring_battle",
            cues=[
                VoiceCue("Parado aí! Chinelo com meia branca não passa nem perto do cordão dourado!", "seguranca_vip", 0.42, pan=-0.25),
                VoiceCue("Libera o rapaz que o carro dele tá tocando a nossa frequência!", "deboche_f", 0.22, pan=0.28),
                VoiceCue("Ah, se tá sintonizado na Balada VIP então a porta tá aberta!", "hype_dj", 0.42),
                VoiceCue("Sobe o som da pista! Balada VIP!", "hype_dj", 0.44, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "09_Balada_VIP",
        "Balada VIP",
        CrazySpotSpec(
            filename="geral_pix_do_camarote.mp3",
            title="Pix do Camarote - Balada VIP",
            artist="ViceWaves Radio Show",
            bed_builder="gta_commercial",
            cues=[
                VoiceCue("PROMOÇÃO RELÂMPAGO DO CAMAROTE! Seu saldo foi convertido em centavos com sucesso!", "vendedor_tv", 0.40),
                VoiceCue("APAGA ESSE APLICATIVO E FINGE QUE A CONTA NÃO EXISTE ATÉ SEGUNDA!", "esquilo_turbo", 0.20, pan=-0.28),
                VoiceCue("Taxas de conveniência não reembolsáveis; a pista aqui no rádio continua gratuita.", "disclaimer_turbo", 0.35),
                VoiceCue("Balada VIP! Zero tarifa, cem por cento pista!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "09_Balada_VIP",
        "Balada VIP",
        CrazySpotSpec(
            filename="noite_ultimo_copo_mentira.mp3",
            title="So Mais Uma Musica - Balada VIP",
            artist="ViceWaves Radio Show",
            bed_builder="standup_rimshot",
            cues=[
                VoiceCue("São três da manhã, juro que vou ouvir só mais uma música e ir dormir!", "ouvinte_tel", 0.42, pan=-0.30),
                VoiceCue("Você falou a mesma mentira há sete músicas atrás, campeão!", "deboche_f", 0.22, pan=0.28),
                VoiceCue("Os astros da pista avisam: seu sono foi adiado oficialmente.", "astrologa", 0.45, pan=-0.20),
                VoiceCue("Balada VIP! Ninguém vai embora cedo!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    # --- 10_Forro_e_Sertanejo (4 formatos distintos) ---
    StationSpotSpec(
        "10_Forro_e_Sertanejo",
        "Forró e Sertanejo",
        CrazySpotSpec(
            filename="geral_botina_no_asfalto.mp3",
            title="Piseiro no Semaforo - Forro e Sertanejo",
            artist="ViceWaves Radio Show",
            bed_builder="doc_natureza",
            cues=[
                VoiceCue("No semáforo, flagra-se o raro dançarino de piseiro tentando equilibrar embreagem e chapéu...", "narrador_doc", 0.42),
                VoiceCue("O pé esquerdo tá no freio e o direito tá fazendo a coreografia sozinho!", "ouvinte_tel", 0.22, pan=-0.30),
                VoiceCue("Segura essa botina aí que o sinal já vai abrir!", "deboche_f", 0.42, pan=0.28),
                VoiceCue("Forró e Sertanejo! No ritmo da poeira e do asfalto!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "10_Forro_e_Sertanejo",
        "Forró e Sertanejo",
        CrazySpotSpec(
            filename="geral_ex_bloqueada_sqn.mp3",
            title="Superei a Ex So Que Nao - Forro e Sertanejo",
            artist="ViceWaves Radio Show",
            bed_builder="zap_vazado",
            cues=[
                VoiceCue("Alô rádio! Quero mandar áudio falando que superei minha ex cem por cento!", "zap_audio", 0.40, pan=-0.32),
                VoiceCue("Beleza! Então canta esse refrão aqui sem chorar no volante...", "deboche_f", 0.22, pan=0.28),
                VoiceCue("Ah não, essa música não vale! Eu vou ligar pra ela agora mesmo!", "ouvinte_tel", 0.42, pan=-0.28),
                VoiceCue("Forró e Sertanejo! Sofre com estilo, meu parceiro!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "10_Forro_e_Sertanejo",
        "Forró e Sertanejo",
        CrazySpotSpec(
            filename="geral_chapeu_no_arcondicionado.mp3",
            title="Chapeu no Teto do Carro - Forro e Sertanejo",
            artist="ViceWaves Radio Show",
            bed_builder="ring_battle",
            cues=[
                VoiceCue("Tira esse chapéu enorme dentro do carro que tá raspando o teto todo!", "mae_brava", 0.42, pan=-0.28),
                VoiceCue("Chapéu faz parte da alma do modão! Sem ele a música não bate igual!", "ouvinte_tel", 0.22, pan=0.30),
                VoiceCue("Aumenta o ar-condicionado e solta a sanfona que o resto a gente resolve!", "deboche_f", 0.42, pan=-0.20),
                VoiceCue("Forró e Sertanejo! Raiz e batida no máximo!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "10_Forro_e_Sertanejo",
        "Forró e Sertanejo",
        CrazySpotSpec(
            filename="dirigindo_seresta_no_farol.mp3",
            title="Seresta no Farol - Forro e Sertanejo",
            artist="ViceWaves Radio Show",
            bed_builder="vintage_vinyl_am",
            cues=[
                VoiceCue("Olhei pro carro do lado no sinal e o cara tava cantando sofrência batendo no peito...", "locutor_am", 0.42, pan=0.26),
                VoiceCue("Pior que ele piscou o farol alto pra eu cantar junto no refrão!", "ouvinte_tel", 0.22, pan=-0.30),
                VoiceCue("Virou dueto de trânsito! Mete marcha nessa seresta!", "hype_dj", 0.42),
                VoiceCue("Forró e Sertanejo! Juntando corações no trânsito!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    # --- 11_Chuva_e_Madrugada (4 formatos distintos) ---
    StationSpotSpec(
        "11_Chuva_e_Madrugada",
        "Chuva e Madrugada",
        CrazySpotSpec(
            filename="chuva_parabrisa_dramatico.mp3",
            title="Clipe Triste no Parabrisa - Chuva e Madrugada",
            artist="ViceWaves Radio Show",
            bed_builder="cinema_trailer",
            cues=[
                VoiceCue("As gotas escorrem pelo vidro... você olha pro horizonte em câmera lenta...", "novela_drama", 0.48),
                VoiceCue("Buzina atrás de você porque o sinal abriu faz dez segundos, ator de novela!", "deboche_f", 0.25, pan=0.30),
                VoiceCue("Continua dirigindo no seu clipe particular... aqui na Chuva e Madrugada.", "calma_fake", 0.50, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "11_Chuva_e_Madrugada",
        "Chuva e Madrugada",
        CrazySpotSpec(
            filename="noite_geladeira_vazia.mp3",
            title="Geladeira da Madrugada - Chuva e Madrugada",
            artist="ViceWaves Radio Show",
            bed_builder="asmr_madrugada",
            cues=[
                VoiceCue("Quatro da manhã... você abre a geladeira esperando um banquete iluminado...", "calma_fake", 0.50),
                VoiceCue("Só tem meio limão seco, ketchup vencido e uma jarra de água vazia.", "ouvinte_tel", 0.25, pan=-0.28),
                VoiceCue("Pelo menos a trilha sonora tá rica. Chuva e Madrugada com você.", "calma_fake", 0.50, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "11_Chuva_e_Madrugada",
        "Chuva e Madrugada",
        CrazySpotSpec(
            filename="geral_cobertor_de_orelha.mp3",
            title="Previsao de Preguica - Chuva e Madrugada",
            artist="ViceWaves Radio Show",
            bed_builder="doc_natureza",
            cues=[
                VoiceCue("Os astros e a meteorologia concordam: noventa e nove por cento de chance de querer só cobertor.", "astrologa", 0.45),
                VoiceCue("E o outro um por cento é dar uma volta tranquila pela cidade vazia.", "calma_fake", 0.28),
                VoiceCue("Abaixa os ombros e aproveita a paz na Chuva e Madrugada.", "deboche_f", 0.48, pan=0.22, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "11_Chuva_e_Madrugada",
        "Chuva e Madrugada",
        CrazySpotSpec(
            filename="geral_gato_julgando.mp3",
            title="Gato Julgando - Chuva e Madrugada",
            artist="ViceWaves Radio Show",
            bed_builder="vintage_vinyl_am",
            cues=[
                VoiceCue("Silêncio absoluto... só a agulha no vinil e a garoa batendo no vidro...", "calma_fake", 0.45),
                VoiceCue("Até o gato da vizinha olhou pela janela me julgando por ainda estar acordado!", "ouvinte_tel", 0.25, pan=-0.28),
                VoiceCue("Ignora o gato, aumenta devagar e segue na Chuva e Madrugada.", "deboche_f", 0.48, pan=0.22, hook_fx=True),
            ],
        ),
    ),
    # --- 13_Anime (6 formatos distintos) ---
    StationSpotSpec(
        "13_Anime",
        "Anime FM",
        CrazySpotSpec(
            filename="geral_abertura_pulada.mp3",
            title="Proibido Pular Abertura - Anime FM",
            artist="ViceWaves Radio Show",
            bed_builder="breaking_news",
            cues=[
                VoiceCue("Plantão urgente! Detectamos tentativa criminosa de pular a música de abertura!", "robo_aviso", 0.50),
                VoiceCue("QUE BLASFÊMIA! Quem pula abertura pega dez anos de trânsito lento!", "maluco_mega", 0.18, stutter=True, pan=-0.22),
                VoiceCue("Aumenta o volume e canta o refrão mesmo sem saber japonês!", "deboche_f", 0.42, pan=0.28),
                VoiceCue("Anime FM! Toda faixa aqui é abertura de temporada!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "13_Anime",
        "Anime FM",
        CrazySpotSpec(
            filename="geral_poder_da_amizade.mp3",
            title="Poder da Amizade - Anime FM",
            artist="ViceWaves Radio Show",
            bed_builder="anime_katana_battle",
            cues=[
                VoiceCue("Tolo mortal... seu carro jamais subirá essa ladeira com tão pouca gasolina!", "vilao_anime", 0.45),
                VoiceCue("AÍ TOCOU O TEMA DA VIRADA E O MOTOR GANHOU DUZENTOS CAVALOS DO NADA!", "esquilo_turbo", 0.18),
                VoiceCue("Nenhuma física explica, só o poder da amizade e do rádio!", "deboche_f", 0.42, pan=0.28),
                VoiceCue("Anime FM! Elevando seu ki no talo!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "13_Anime",
        "Anime FM",
        CrazySpotSpec(
            filename="geral_protagonista_de_cabelo.mp3",
            title="Cabelo de Protagonista - Anime FM",
            artist="ViceWaves Radio Show",
            bed_builder="doc_natureza",
            cues=[
                VoiceCue("Nota de campo: se alguém entrar no carro com cabelo azul espetado e olhar misterioso...", "narrador_doc", 0.45),
                VoiceCue("Pode esquecer! Ele acabou de virar o protagonista e você virou figurante!", "deboche_f", 0.22, pan=0.30),
                VoiceCue("Pelo menos o figurante dirige com a melhor trilha sonora da cidade!", "ouvinte_tel", 0.42, pan=-0.28),
                VoiceCue("Anime FM! A trilha do seu arco principal!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "13_Anime",
        "Anime FM",
        CrazySpotSpec(
            filename="geral_legenda_ou_dublado.mp3",
            title="Legendado ou Dublado - Anime FM",
            artist="ViceWaves Radio Show",
            bed_builder="ring_battle",
            cues=[
                VoiceCue("Eu só dirijo escutando versão original em japonês com legenda imaginária!", "ouvinte_tel", 0.42, pan=-0.30),
                VoiceCue("Ah para! Nada supera ouvir o golpe gritado em português com emoção de estúdio!", "personal_surtado", 0.22, pan=0.28),
                VoiceCue("Parem de brigar que na música todo mundo canta junto errado mesmo!", "deboche_f", 0.42, pan=-0.18),
                VoiceCue("Anime FM! Unindo todas as tribos otaku!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "13_Anime",
        "Anime FM",
        CrazySpotSpec(
            filename="geral_episodio_filler.mp3",
            title="Zero Filler - Anime FM",
            artist="ViceWaves Radio Show",
            bed_builder="arcade_8bit",
            cues=[
                VoiceCue("Hoje teremos o episódio filler onde ninguém luta e só ficam conversando na praia...", "calma_fake", 0.42, tape_stop_end=True),
                VoiceCue("CORTA ESSA ENROLAÇÃO! AQUI NÃO TEM RESUMO DOS CAPÍTULOS ANTERIORES NÃO!", "esquilo_turbo", 0.18),
                VoiceCue("Só arco final, batalha épica e guitarra voando alto!", "deboche_f", 0.42, pan=0.28),
                VoiceCue("Anime FM! Direto pro clímax!", "hype_dj", 0.42, hook_fx=True),
            ],
        ),
    ),
    StationSpotSpec(
        "13_Anime",
        "Anime FM",
        CrazySpotSpec(
            filename="velocidade_modo_turbo_isekai.mp3",
            title="Cuidado com o Isekai - Anime FM",
            artist="ViceWaves Radio Show",
            bed_builder="speed_radar_flyby",
            cues=[
                VoiceCue("Alerta de alta velocidade! Cuidado ao cruzar a avenida perto de caminhões brancos!", "robo_aviso", 0.42),
                VoiceCue("Se bater um desses, vai acordar num mundo medieval como herói sem internet!", "deboche_f", 0.22, pan=0.28),
                VoiceCue("Acelera limpo e segura o volante com trilha de abertura!", "hype_dj", 0.42),
                VoiceCue("Anime FM! Modo turbo ativado!", "esquilo_turbo", 0.35, hook_fx=True),
            ],
        ),
    ),
]


def main() -> int:
    parser = argparse.ArgumentParser(description="Gera 49 vinhetas Vol. 3 com 14 formatos, 20+ SFX e músicas reais.")
    parser.add_argument("--stations-root", type=Path, default=STATIONS_ROOT)
    parser.add_argument("--manifest", type=Path, default=DEFAULT_MANIFEST_PATH)
    parser.add_argument("--only", default="", help="Filtra por substring no filename, station_dir, title ou bed_builder")
    parser.add_argument("--force", action="store_true", help="Regenera mesmo se o MP3 já existir")
    args = parser.parse_args()

    ffmpeg_exe, ffprobe_exe = find_ffmpeg_pair()
    targets = list(enumerate(VOL3_SPOTS))
    if args.only:
        needle = args.only.lower()
        targets = [
            (orig_i, s)
            for orig_i, s in targets
            if needle in s.station_dir.lower()
            or needle in s.spot.filename.lower()
            or needle in s.spot.title.lower()
            or needle in s.spot.bed_builder.lower()
        ]
        print(f"Filtro --only={args.only!r}: {len(targets)} de {len(VOL3_SPOTS)} spots.")

    manifest_rows = []
    ok = 0
    skipped = 0
    for step_idx, (orig_i, entry) in enumerate(targets, 1):
        out_dir = args.stations_root / entry.station_dir / "vinhetas"
        dest = out_dir / entry.spot.filename
        if dest.is_file() and dest.stat().st_size > 40_000 and not args.force:
            print(f"[{step_idx}/{len(targets)}] SKIP (já existe): {entry.station_dir}/{entry.spot.filename}", flush=True)
            skipped += 1
        else:
            render_vol3_spot(ffmpeg_exe, ffprobe_exe, entry.spot, entry.station_dir, orig_i, out_dir)
            size_kb = dest.stat().st_size / 1024.0
            print(f"[{step_idx}/{len(targets)}] OK [{entry.spot.bed_builder}]: {entry.station_dir}/vinhetas/{entry.spot.filename} ({size_kb:.1f} KB)", flush=True)
            ok += 1

        manifest_rows.append(
            {
                "station_dir": entry.station_dir,
                "station_label": entry.station_label,
                "filename": entry.spot.filename,
                "path": str(dest),
                "title": entry.spot.title,
                "bed_builder": entry.spot.bed_builder,
                "style_label": STYLE_LABELS.get(entry.spot.bed_builder, entry.spot.bed_builder),
                "cues": [
                    {
                        "persona": c.persona,
                        "persona_label": PERSONA_LABELS.get(c.persona, c.persona),
                        "text": c.text,
                    }
                    for c in entry.spot.cues
                ],
            }
        )

    args.manifest.parent.mkdir(parents=True, exist_ok=True)
    args.manifest.write_text(json.dumps(manifest_rows, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"\nResumo Vol. 3: {ok} geradas, {skipped} mantidas, manifesto salvo em {args.manifest}", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
