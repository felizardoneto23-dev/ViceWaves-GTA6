"""ViceWaves — Gerador de Vinhetas Engraçadas, Animadas e Não-Lineares.

Combina múltiplas vozes neurais PT-BR (`edge-tts`) + filtros de personagem no FFmpeg
(locutor de trailer de cinema, ouvinte no telefone, DJ frenético, robô de bordo,
locutora calma interrompida) + efeitos clássicos de rádio pirata/Jovem Pan
(record scratch, airhorn, laser zap, sintonia de rádio AM/FM, telefone tocando,
mola cartoon, stutter de corte "PA-PA-PA-PARA TUDO!", tape-stop e troca brusca de beat).
"""

from __future__ import annotations

import argparse
import asyncio
import dataclasses
import hashlib
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

from vinheta_studio import (  # noqa: E402
    SR,
    _apply_hook_doubler,
    _apply_tail_pingpong_echo,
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

DEFAULT_CRAZY_DIR = Path(
    r"C:\Jogos_C\GTA_VI_Vodka\scripts\vicewaves_stations\.preview_vinhetas_loucas"
)
STATIONS_ROOT = Path(r"C:\Jogos_C\GTA_VI_Vodka\scripts\vicewaves_stations")
LAUGHS_DIR = TOOLS_DIR / "risadas_prontas"
TTS_CACHE_DIR = TOOLS_DIR / ".cache_vozes_loucas"

_PTBR_PHONETIC_RULES: tuple[tuple[re.Pattern[str], str], ...] = (
    (re.compile(r"\bVice\s+City\b", re.IGNORECASE), "Váisse Ciri"),
    (re.compile(r"\bViceWaves\b", re.IGNORECASE), "Váisse Uêives"),
    (re.compile(r"\bAfterhours\b", re.IGNORECASE), "Áfter Áuers"),
    (re.compile(r"\bRewind\b", re.IGNORECASE), "Riuáind"),
    (re.compile(r"\bSubZero\b", re.IGNORECASE), "Sâb Zírou"),
    (re.compile(r"\bdrive-thru\b", re.IGNORECASE), "dráive trú"),
    (re.compile(r"\bBluetooth\b", re.IGNORECASE), "Blútuf"),
    (re.compile(r"\bplaylist\b", re.IGNORECASE), "plêilist"),
    (re.compile(r"\bMC\s+Kevin\b", re.IGNORECASE), "Emi Cê Kévin"),
    (re.compile(r"\bMC\s+Davi\b", re.IGNORECASE), "Emi Cê Daví"),
)


def _tts_phonetic_ptbr(text: str) -> str:
    """Converts English loanwords to PT-BR phonetic spelling strictly for spoken TTS."""
    out = text
    for pat, repl in _PTBR_PHONETIC_RULES:
        out = pat.sub(repl, out)
    return out


# ---------------------------------------------------------------------------
# 1. Crazy Radio SFX Synthesizers (48 kHz Stereo float32)
# ---------------------------------------------------------------------------


def _synth_record_scratch(dur_s: float = 0.44, amp: float = 0.58) -> np.ndarray:
    """Turntable vinyl brake + double zip-back scratch."""
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    # Chirp back-and-forth scratch frequency curve
    f_curve = 950.0 + 720.0 * np.sin(2.0 * np.pi * 6.5 * t) - 1100.0 * (t / dur_s)
    f_curve = np.maximum(110.0, f_curve)
    phase = 2.0 * np.pi * np.cumsum(f_curve) / SR
    grit = np.tanh(1.8 * np.sin(phase) + 0.7 * np.sin(phase * 2.02) + 0.35 * np.sin(phase * 3.1))
    rng = np.random.default_rng(707)
    needle = _butter_bandpass(rng.normal(0.0, 0.35, n).astype(np.float32), 1100.0, 6800.0, order=2)
    env = np.minimum(1.0, t / 0.008) * np.exp(-t * 3.2) * (1.0 - (t / dur_s) ** 4)
    mono = (grit * 0.76 + needle * 0.45) * env
    st = _stereo_widen(mono.astype(np.float32), spread_ms=4.5, width=0.65)
    peak = float(np.max(np.abs(st))) + 1e-6
    return (st / peak * amp).astype(np.float32)


def _synth_airhorn(
    bursts: tuple[float, ...] = (0.14, 0.14, 0.52), gap_s: float = 0.065, amp: float = 0.44
) -> np.ndarray:
    """Classic FM / Paredão multi-burst brassy airhorn."""
    total_s = sum(bursts) + gap_s * max(0, len(bursts) - 1) + 0.35
    total_n = int(total_s * SR)
    out = np.zeros((total_n, 2), dtype=np.float32)
    cursor = 0.0
    for b_idx, dur in enumerate(bursts):
        bn = int(dur * SR)
        t = np.linspace(0.0, dur, bn, dtype=np.float64)
        glide = 1.0 - 0.045 * np.minimum(1.0, t / 0.04) - (0.08 * max(0.0, (t[-1] - 0.15)) if dur > 0.3 else 0.0)
        # Detuned chord triad (Bb4, C#5, F5) rich in odd/even brass harmonics
        chord_l = np.zeros(bn, dtype=np.float64)
        chord_r = np.zeros(bn, dtype=np.float64)
        for f in (466.16, 554.37, 698.46, 932.33):
            fl = f * 0.996 * (1.0 - 0.03 * (t / dur) ** 2)
            fr = f * 1.004 * (1.0 - 0.03 * (t / dur) ** 2)
            ph_l = 2.0 * np.pi * np.cumsum(fl) / SR
            ph_r = 2.0 * np.pi * np.cumsum(fr) / SR
            chord_l += np.tanh(2.1 * (np.sin(ph_l) + 0.55 * np.sin(2.0 * ph_l) + 0.30 * np.sin(3.0 * ph_l)))
            chord_r += np.tanh(2.1 * (np.sin(ph_r) + 0.55 * np.sin(2.0 * ph_r) + 0.30 * np.sin(3.0 * ph_r)))
        del glide
        env = _env_fade(bn, attack_s=0.010, release_s=min(0.055, dur * 0.35))
        burst_st = np.stack([chord_l, chord_r], axis=1).astype(np.float32) * env[:, None]
        burst_st = _butter_bandpass(burst_st, 350.0, 5800.0, order=2)
        pk = float(np.max(np.abs(burst_st))) + 1e-6
        _place(out, (burst_st / pk * amp).astype(np.float32), cursor)
        cursor += dur + gap_s
        del b_idx
    return _stereo_plate_reverb(out[:total_n], wet=0.20, predelay_ms=16.0)[:total_n]


def _synth_laser_zap(
    dur_s: float = 0.36, f_hi: float = 4800.0, f_lo: float = 165.0, amp: float = 0.40
) -> np.ndarray:
    """Snappy sci-fi / radio transition laser zap."""
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    freq = f_lo + (f_hi - f_lo) * np.exp(-t * 14.5)
    phase = 2.0 * np.pi * np.cumsum(freq) / SR
    sig = np.tanh(1.6 * np.sin(phase) + 0.5 * np.sin(phase * 2.0)) * np.exp(-t * 5.2)
    st = _stereo_widen(sig.astype(np.float32), spread_ms=5.5, width=0.70)
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


def _synth_radio_tuning(dur_s: float = 0.95, amp: float = 0.30) -> np.ndarray:
    """FM/AM dial scan static + sweeping heterodyne whistles + station clicks."""
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    rng = np.random.default_rng(404)
    static_l = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 750.0, 6200.0, order=2)
    static_r = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 750.0, 6200.0, order=2)
    static = np.stack([static_l, static_r], axis=1)

    whistle_f = 900.0 + 1800.0 * np.abs(np.sin(2.0 * np.pi * 2.8 * t))
    whistle = np.sin(2.0 * np.pi * np.cumsum(whistle_f) / SR) * (0.35 + 0.45 * np.sin(2.0 * np.pi * 5.0 * t))
    whistle_st = _stereo_widen(whistle.astype(np.float32), spread_ms=4.0, width=0.6)

    # Periodic dial-stop blips
    gate = 0.65 + 0.35 * np.sin(2.0 * np.pi * 9.5 * t)
    out = (static * 0.62 + whistle_st * 0.38) * gate[:, None] * _env_fade(n, 0.03, 0.08)[:, None]
    pk = float(np.max(np.abs(out))) + 1e-6
    return (out / pk * amp).astype(np.float32)


def _synth_phone_ring(rings: int = 2, amp: float = 0.28) -> np.ndarray:
    """Classic Brazilian double phone ring + pickup click."""
    ring_dur = 0.55
    gap_dur = 0.42
    total_s = rings * (ring_dur + gap_dur) + 0.15
    n = int(total_s * SR)
    out = np.zeros((n, 2), dtype=np.float32)
    for r in range(rings):
        rn = int(ring_dur * SR)
        t = np.linspace(0.0, ring_dur, rn, dtype=np.float64)
        tone = (np.sin(2.0 * np.pi * 425.0 * t) + 0.45 * np.sin(2.0 * np.pi * 440.0 * t)) * (
            0.55 + 0.45 * np.sin(2.0 * np.pi * 24.0 * t)
        )
        tone *= _env_fade(rn, 0.012, 0.025)
        st = np.stack([tone, tone], axis=1).astype(np.float32)
        pk = float(np.max(np.abs(st))) + 1e-6
        _place(out, (st / pk * amp).astype(np.float32), r * (ring_dur + gap_dur))
    # Line pickup click near end
    c_start = max(0, n - int(0.10 * SR))
    cn = min(int(0.03 * SR), n - c_start)
    ct = np.linspace(0.0, cn / SR, cn)
    click = np.sin(2.0 * np.pi * 320.0 * ct) * np.exp(-ct * 140.0) * amp * 0.9
    out[c_start : c_start + cn, :] += click[:, None].astype(np.float32)
    return out


def _synth_siren_whoop(dur_s: float = 0.62, amp: float = 0.30) -> np.ndarray:
    """Two quick party/emergency siren blips."""
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    freq = 640.0 + 760.0 * np.sin(np.pi * (t % (dur_s * 0.5)) / (dur_s * 0.5))
    sig = np.tanh(1.5 * np.sin(2.0 * np.pi * np.cumsum(freq) / SR)) * _env_fade(n, 0.02, 0.05)
    st = _stereo_widen(sig.astype(np.float32), spread_ms=7.0, width=0.6)
    pk = float(np.max(np.abs(st))) + 1e-6
    return _stereo_plate_reverb((st / pk * amp).astype(np.float32), wet=0.22)[:n]


def _synth_cartoon_boing(dur_s: float = 0.42, amp: float = 0.38) -> np.ndarray:
    """Comic spring boing sound effect."""
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    pitch_sweep = 190.0 + 360.0 * (1.0 - np.exp(-t * 6.5)) + 55.0 * np.sin(2.0 * np.pi * 22.0 * t)
    sig = (np.sin(2.0 * np.pi * np.cumsum(pitch_sweep) / SR) + 0.35 * np.sin(4.0 * np.pi * np.cumsum(pitch_sweep) / SR))
    sig *= np.exp(-t * 4.2) * np.minimum(1.0, t / 0.008)
    st = _stereo_widen(sig.astype(np.float32), spread_ms=4.5, width=0.55)
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


def _synth_dubstep_wobble(dur_s: float = 4.2, f_bass: float = 55.0, bpm: float = 140.0, amp: float = 0.44) -> np.ndarray:
    """Gritty 140 BPM LFO wobble bass for SubZero spots."""
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    beat_hz = bpm / 60.0
    # Step between quarter-note wobble and triple-time wobble
    lfo_rate = np.where((t % (2.0 / beat_hz)) < (1.0 / beat_hz), beat_hz * 2.0, beat_hz * 3.0)
    lfo = 0.5 - 0.5 * np.cos(2.0 * np.pi * np.cumsum(lfo_rate) / SR)
    raw = (
        np.sin(2.0 * np.pi * f_bass * t)
        + 0.65 * np.sin(4.0 * np.pi * f_bass * t)
        + 0.45 * np.sin(6.0 * np.pi * f_bass * t)
        + 0.35 * np.sin(8.0 * np.pi * f_bass * t)
        + 0.25 * np.sin(10.0 * np.pi * f_bass * t)
    )
    grit = np.tanh(raw * (1.0 + 2.4 * lfo))
    mid_buzz = _butter_bandpass(grit.astype(np.float32), 180.0, 2600.0, order=2) * (0.35 + 0.85 * lfo.astype(np.float32))
    sub = _butter_lowpass(grit.astype(np.float32), 130.0, order=2) * 0.72
    mono = (sub + mid_buzz) * _env_fade(n, 0.015, 0.25)
    st = _stereo_widen(mono.astype(np.float32), spread_ms=7.0, width=0.55)
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


# ---------------------------------------------------------------------------
# 2. Non-Linear Vocal Edits & Stereo Placement
# ---------------------------------------------------------------------------


def _apply_stutter_chop(voice: np.ndarray, chop_ms: float = 115.0, repeats: int = 3) -> np.ndarray:
    """Stutters the opening syllable L/R ('PA-PA-PA-PARA TUDO!') like classic radio hype edits."""
    mono = np.max(np.abs(voice), axis=1)
    pk = float(np.max(mono))
    if pk < 1e-4:
        return voice
    onset = int(np.where(mono > pk * 0.06)[0][0])
    chop_n = int(chop_ms * 0.001 * SR)
    if onset + chop_n >= len(voice):
        return voice
    slice_arr = voice[onset : onset + chop_n].copy()
    slice_arr *= _env_fade(len(slice_arr), attack_s=0.004, release_s=0.014)[:, None]
    gap_n = int(0.032 * SR)
    blocks: list[np.ndarray] = []
    for r in range(repeats):
        blk = slice_arr.copy()
        if r % 2 == 0:
            blk[:, 0] *= 1.05
            blk[:, 1] *= 0.42
        else:
            blk[:, 0] *= 0.42
            blk[:, 1] *= 1.05
        blocks.append(blk)
        blocks.append(np.zeros((gap_n, 2), dtype=np.float32))
    blocks.append(voice[onset:])
    return np.concatenate(blocks, axis=0).astype(np.float32)


def _apply_tape_stop_voice(voice: np.ndarray, tail_s: float = 0.36) -> np.ndarray:
    """Turntable power-off pitch dive at the end of an interrupted clip."""
    tail_n = min(len(voice), int(tail_s * SR))
    if tail_n < 400:
        return voice
    head = voice[:-tail_n]
    tail = voice[-tail_n:]
    # Slow reading pointer monotonically down to stall
    u = np.linspace(0.0, 1.0, tail_n, dtype=np.float64)
    speed = np.maximum(0.08, 1.0 - 0.90 * (u ** 1.35))
    pos = np.cumsum(speed)
    pos = pos / max(pos[-1], 1e-6) * (tail_n - 1)
    idx = np.arange(tail_n, dtype=np.float64)
    slowed = np.zeros_like(tail)
    slowed[:, 0] = np.interp(pos, idx, tail[:, 0])
    slowed[:, 1] = np.interp(pos, idx, tail[:, 1])
    slowed *= _env_fade(tail_n, attack_s=0.005, release_s=0.09)[:, None]
    return np.concatenate([head, slowed], axis=0).astype(np.float32)


def _pan_stereo(sig: np.ndarray, pan: float) -> np.ndarray:
    """Pans a stereo/mono clip gently (-1.0 left .. +1.0 right)."""
    if abs(pan) < 0.01:
        return sig
    g_l = float(np.cos((pan + 1.0) * 0.25 * np.pi)) * 1.15
    g_r = float(np.sin((pan + 1.0) * 0.25 * np.pi)) * 1.15
    mono = 0.5 * (sig[:, 0] + sig[:, 1])
    return np.stack([mono * g_l, mono * g_r], axis=1).astype(np.float32)


# ---------------------------------------------------------------------------
# 3. TTS + FFmpeg Character Personas
# ---------------------------------------------------------------------------


@dataclasses.dataclass(frozen=True)
class VoicePersona:
    key: str
    voice: str
    rate: str
    pitch: str
    ffmpeg_af: str


PERSONAS: dict[str, VoicePersona] = {
    "hype_dj": VoicePersona(
        key="hype_dj",
        voice="pt-BR-AntonioNeural",
        rate="+13%",
        pitch="+2Hz",
        ffmpeg_af=(
            "highpass=f=85,equalizer=f=150:t=q:w=1.1:g=3.2,"
            "equalizer=f=3100:t=q:w=1.5:g=-2.0,equalizer=f=8200:t=h:w=0.9:g=2.6,"
            "acompressor=threshold=-16dB:ratio=4.0:attack=8:release=120:makeup=4.0,alimiter=limit=0.92"
        ),
    ),
    "deboche_f": VoicePersona(
        key="deboche_f",
        voice="pt-BR-ThalitaMultilingualNeural",
        rate="+10%",
        pitch="+2Hz",
        ffmpeg_af=(
            "highpass=f=100,equalizer=f=190:t=q:w=1.2:g=2.0,"
            "equalizer=f=5400:t=h:w=0.9:g=2.5,"
            "acompressor=threshold=-16dB:ratio=3.5:attack=10:release=130:makeup=3.5,alimiter=limit=0.92"
        ),
    ),
    "calma_fake": VoicePersona(
        key="calma_fake",
        voice="pt-BR-FranciscaNeural",
        rate="-8%",
        pitch="-2Hz",
        ffmpeg_af=(
            "highpass=f=90,equalizer=f=220:t=q:w=1.0:g=2.2,"
            "equalizer=f=4500:t=h:w=0.9:g=1.4,"
            "acompressor=threshold=-18dB:ratio=2.8:attack=15:release=160:makeup=2.5,alimiter=limit=0.90"
        ),
    ),
    "trailer_deus": VoicePersona(
        key="trailer_deus",
        voice="pt-BR-AntonioNeural",
        rate="-6%",
        pitch="-6Hz",
        ffmpeg_af=(
            "highpass=f=55,asetrate=48000*0.81,aresample=48000,atempo=1.235,"
            "equalizer=f=105:t=q:w=0.9:g=5.5,equalizer=f=280:t=q:w=1.4:g=-2.5,"
            "equalizer=f=5500:t=h:w=0.9:g=2.0,"
            "acompressor=threshold=-15dB:ratio=4.5:attack=10:release=150:makeup=4.5,alimiter=limit=0.92"
        ),
    ),
    "ouvinte_tel": VoicePersona(
        key="ouvinte_tel",
        voice="pt-BR-AntonioNeural",
        rate="+15%",
        pitch="+4Hz",
        ffmpeg_af=(
            "highpass=f=420,lowpass=f=2350,acrusher=bits=8:mode=log:aa=1,"
            "equalizer=f=1350:t=q:w=1.2:g=4.5,"
            "acompressor=threshold=-14dB:ratio=5.0:attack=6:release=90:makeup=4.0,alimiter=limit=0.90"
        ),
    ),
    "maluco_mega": VoicePersona(
        key="maluco_mega",
        voice="pt-BR-AntonioNeural",
        rate="+16%",
        pitch="+6Hz",
        ffmpeg_af=(
            "asetrate=48000*1.16,aresample=48000,atempo=0.862,"
            "highpass=f=480,lowpass=f=3600,equalizer=f=1900:t=q:w=1.1:g=5.0,"
            "acompressor=threshold=-14dB:ratio=5.5:attack=5:release=90:makeup=4.5,alimiter=limit=0.90"
        ),
    ),
    "robo_aviso": VoicePersona(
        key="robo_aviso",
        voice="pt-BR-FranciscaNeural",
        rate="+4%",
        pitch="-3Hz",
        ffmpeg_af=(
            "highpass=f=220,lowpass=f=4800,flanger=delay=4:depth=2:speed=2.2,"
            "aphaser=in_gain=0.6:out_gain=0.8:delay=3.0:decay=0.45:speed=1.5,"
            "acompressor=threshold=-15dB:ratio=4.0:attack=6:release=100:makeup=3.5,alimiter=limit=0.90"
        ),
    ),
    "mae_brava": VoicePersona(
        key="mae_brava",
        voice="pt-BR-FranciscaNeural",
        rate="+22%",
        pitch="+6Hz",
        ffmpeg_af=(
            "highpass=f=320,lowpass=f=4200,equalizer=f=2200:t=q:w=1.2:g=4.5,"
            "acompressor=threshold=-15dB:ratio=4.5:attack=6:release=100:makeup=4.0,alimiter=limit=0.90"
        ),
    ),
    "seguranca_vip": VoicePersona(
        key="seguranca_vip",
        voice="pt-BR-AntonioNeural",
        rate="-4%",
        pitch="-5Hz",
        ffmpeg_af=(
            "highpass=f=65,asetrate=48000*0.86,aresample=48000,atempo=1.163,"
            "equalizer=f=125:t=q:w=1.0:g=4.5,equalizer=f=320:t=q:w=1.4:g=-2.0,"
            "acompressor=threshold=-16dB:ratio=4.0:attack=10:release=130:makeup=4.0,alimiter=limit=0.92"
        ),
    ),
    "personal_surtado": VoicePersona(
        key="personal_surtado",
        voice="pt-BR-AntonioNeural",
        rate="+22%",
        pitch="+4Hz",
        ffmpeg_af=(
            "highpass=f=140,equalizer=f=2400:t=q:w=1.2:g=4.0,equalizer=f=7500:t=h:w=0.9:g=2.5,"
            "acompressor=threshold=-13dB:ratio=5.5:attack=4:release=85:makeup=4.8,alimiter=limit=0.92"
        ),
    ),
}


def _load_audio_clip(
    ffmpeg_exe: str,
    path: Path,
    start_s: float = 0.0,
    dur_s: float | None = None,
    amp: float = 0.45,
    fade_in: float = 0.04,
    fade_out: float = 0.18,
    lpf_hz: float | None = None,
) -> np.ndarray | None:
    """Decodes an MP3/WAV segment at 48kHz stereo float32 with optional LPF and fades."""
    if not path.is_file():
        return None
    with tempfile.TemporaryDirectory(prefix="vw_clip_") as td:
        wav_out = Path(td) / "clip.wav"
        cmd = [ffmpeg_exe, "-y"]
        if start_s > 0.0:
            cmd.extend(["-ss", f"{start_s:.3f}"])
        cmd.extend(["-i", str(path)])
        if dur_s is not None and dur_s > 0.0:
            cmd.extend(["-t", f"{dur_s:.3f}"])
        cmd.extend(["-ar", str(SR), "-ac", "2", "-c:a", "pcm_f32le", str(wav_out)])
        res = subprocess.run(cmd, capture_output=True, text=True)
        if res.returncode != 0 or not wav_out.is_file():
            return None
        arr = _read_wav_float32(wav_out)
    if len(arr) < 128:
        return None
    if lpf_hz is not None and lpf_hz > 80.0:
        arr = _butter_lowpass(arr, lpf_hz, order=3)
    arr *= _env_fade(len(arr), attack_s=fade_in, release_s=fade_out)[:, None]
    pk = float(np.max(np.abs(arr))) + 1e-6
    return (arr / pk * amp).astype(np.float32)


def _load_laugh(ffmpeg_exe: str, filename: str, amp: float = 0.56, pan: float = 0.0) -> np.ndarray | None:
    """Loads a real laugh WAV from tools/risadas_prontas/ trimmed and panned cleanly."""
    clip = _load_audio_clip(
        ffmpeg_exe,
        LAUGHS_DIR / filename,
        start_s=0.0,
        dur_s=1.85,
        amp=amp,
        fade_in=0.015,
        fade_out=0.14,
    )
    if clip is None:
        return None
    clip = _trim_voice_tail(clip, min_hold_s=0.05)
    if abs(pan) > 0.01:
        clip = _pan_stereo(clip, pan)
    return clip


def _synth_dialup_modem(dur_s: float = 1.45, amp: float = 0.28) -> np.ndarray:
    """Synthesizes iconic 56k dial-up modem tones + handshake screech."""
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    rng = np.random.default_rng(56)
    out = np.zeros(n, dtype=np.float64)
    # Phase 1: carrier answer tone (2100 Hz with phase reversals)
    p1 = t < dur_s * 0.35
    out[p1] = np.sin(2.0 * np.pi * 2100.0 * t[p1]) * (0.75 + 0.25 * np.sin(2.0 * np.pi * 15.0 * t[p1]))
    # Phase 2: FSK handshake chirps
    p2 = (t >= dur_s * 0.35) & (t < dur_s * 0.68)
    step_f = np.where(((t[p2] * 28.0).astype(int) % 2) == 0, 1650.0, 1850.0)
    out[p2] = np.sin(2.0 * np.pi * np.cumsum(step_f) / SR)
    # Phase 3: V.90 negotiation static hiss
    p3 = t >= dur_s * 0.68
    hiss = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 650.0, 3400.0, order=2)
    out[p3] = hiss[p3] * 0.9
    mono = (out * _env_fade(n, 0.02, 0.08)).astype(np.float32)
    st = _stereo_widen(mono, spread_ms=4.0, width=0.5)
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


def _synth_gym_whistle(dur_s: float = 0.55, amp: float = 0.34) -> np.ndarray:
    """Athletic pea-whistle shrill burst (2850 Hz trilled at 34 Hz)."""
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    trill_f = 2850.0 + 180.0 * np.sin(2.0 * np.pi * 34.0 * t)
    trill_a = 0.68 + 0.32 * np.sin(2.0 * np.pi * 34.0 * t)
    sig = np.sin(2.0 * np.pi * np.cumsum(trill_f) / SR) * trill_a
    sig *= _env_fade(n, 0.015, 0.06)
    st = _stereo_widen(sig.astype(np.float32), spread_ms=5.0, width=0.55)
    pk = float(np.max(np.abs(st))) + 1e-6
    return _stereo_plate_reverb((st / pk * amp).astype(np.float32), wet=0.22)[:n]


def _synth_bluetooth_chime(amp: float = 0.32) -> np.ndarray:
    """Iconic 2-note ascending Bluetooth connected chime (587 Hz -> 880 Hz)."""
    n = int(0.55 * SR)
    out = np.zeros((n, 2), dtype=np.float32)
    for i, f in enumerate((587.33, 880.0)):
        dur = 0.24
        ln = int(dur * SR)
        t = np.linspace(0.0, dur, ln, dtype=np.float64)
        tone = (np.sin(2.0 * np.pi * f * t) + 0.20 * np.sin(4.0 * np.pi * f * t)) * np.minimum(1.0, t / 0.008) * np.exp(-t * 9.0)
        st = np.stack([tone, tone], axis=1).astype(np.float32) * amp
        _place(out, st, i * 0.14)
    return out


async def _tts_edge_to_mp3(text: str, persona: VoicePersona, out_mp3: Path) -> None:
    import edge_tts

    spoken = _tts_phonetic_ptbr(text)
    TTS_CACHE_DIR.mkdir(parents=True, exist_ok=True)
    key = f"{persona.voice}|{persona.rate}|{persona.pitch}|{spoken}"
    digest = hashlib.sha256(key.encode("utf-8")).hexdigest()[:24]
    cache_mp3 = TTS_CACHE_DIR / f"{digest}.mp3"
    if cache_mp3.is_file() and cache_mp3.stat().st_size > 1024:
        shutil.copy2(cache_mp3, out_mp3)
        return

    backoffs = (1.0, 2.0, 3.0, 4.5, 6.0, 8.0)
    last_err: Exception | None = None
    for attempt in range(1, 8):
        rate = "+0%" if attempt >= 5 else persona.rate
        pitch = "+0Hz" if attempt >= 5 else persona.pitch
        try:
            comm = edge_tts.Communicate(
                text=spoken, voice=persona.voice, rate=rate, pitch=pitch
            )
            await comm.save(str(cache_mp3))
            if cache_mp3.is_file() and cache_mp3.stat().st_size > 1024:
                shutil.copy2(cache_mp3, out_mp3)
                await asyncio.sleep(0.35)
                return
            raise RuntimeError("TTS gerou arquivo vazio")
        except Exception as exc:
            last_err = exc
            if cache_mp3.exists():
                cache_mp3.unlink(missing_ok=True)
            if attempt <= len(backoffs):
                await asyncio.sleep(backoffs[attempt - 1])
    if last_err is not None:
        raise last_err


def _synthesize_persona_clip(
    ffmpeg_exe: str,
    text: str,
    persona_key: str,
    tmp_dir: Path,
    tag: str,
) -> np.ndarray:
    persona = PERSONAS[persona_key]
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
    arr = _trim_voice_tail(_read_wav_float32(proc_wav), min_hold_s=0.06)
    pk = float(np.max(np.abs(arr))) + 1e-6
    return (arr / pk * 0.85).astype(np.float32)


# ---------------------------------------------------------------------------
# 4. Scripted Multi-Act Non-Linear Radio Spots
# ---------------------------------------------------------------------------


@dataclasses.dataclass(frozen=True)
class VoiceCue:
    text: str
    persona: str
    # Timeline cue relative to end of previous voice ("prev_end + delta") or explicit start
    gap_after_prev_s: float
    stutter: bool = False
    tape_stop_end: bool = False
    pan: float = 0.0
    hook_fx: bool = False


@dataclasses.dataclass(frozen=True)
class CrazySpotSpec:
    filename: str
    title: str
    artist: str
    cues: list[VoiceCue]
    bed_builder: str


def _build_crazy_bed(
    kind: str,
    total_s: float,
    cue_spans: list[tuple[float, float]],
    ffmpeg_exe: str,
) -> tuple[np.ndarray, np.ndarray]:
    """Builds dramatic non-linear multi-act beds and laugh/vocal SFX locked to voice cue timestamps."""
    total_n = int(total_s * SR)
    bed = np.zeros((total_n, 2), dtype=np.float32)
    laughs = np.zeros((total_n, 2), dtype=np.float32)

    def _song(rel_path: str, start_s: float, dur_s: float, amp: float = 0.44, fade_in: float = 0.06, fade_out: float = 0.25, lpf_hz: float | None = None) -> np.ndarray | None:
        return _load_audio_clip(ffmpeg_exe, STATIONS_ROOT / rel_path, start_s=start_s, dur_s=dur_s, amp=amp, fade_in=fade_in, fade_out=fade_out, lpf_hz=lpf_hz)

    def _place_laugh(fname: str, at_s: float, amp: float = 0.65, pan: float = 0.0) -> None:
        lg = _load_laugh(ffmpeg_exe, fname, amp=amp, pan=pan)
        if lg is not None:
            _place(laughs, lg, max(0.0, at_s))

    if kind == "baile_interrupt":
        # Act 1: Calm fake classical elevator Rhodes until cue 0 stops
        t_cut = cue_spans[0][1] - 0.04
        act1_n = int(t_cut * SR)
        if act1_n > 200:
            elevator = _synth_chord_progression(
                t_cut, 0.0, [[196.0, 246.94, 293.66, 369.99], [220.0, 261.63, 329.63, 392.0]],
                chord_dur_s=1.8, amp=0.25, lpf_hz=2100.0, epiano=True,
            )
            _place(bed, elevator[:act1_n], 0.0)
        # Hard tape-stop scratch right at cue 0 cutoff + airhorns right after cue 1
        _place(bed, _synth_record_scratch(0.45, amp=0.62), max(0.0, t_cut - 0.08))
        _place(bed, _synth_airhorn((0.13, 0.13, 0.42), gap_s=0.06, amp=0.40), cue_spans[1][1] - 0.05)
        t_drop = cue_spans[2][0] - 0.05
        _place(bed, _synth_sub_drop(1.15, 102.0, 35.0, amp=0.58), max(0.0, t_drop))
        _place(bed, _synth_laser_zap(0.32, amp=0.38), max(0.0, cue_spans[3][0] - 0.14))
        # Act 2: Explosive 130 BPM Baile Tamborzão + bass + synth stabs
        stop_w = (max(t_drop + 1.0, cue_spans[4][0] - 0.55), cue_spans[4][0])
        _place(bed, _synth_reverse_cymbal(0.45, amp=0.26), max(0.0, stop_w[1] - 0.45))
        _place(bed, _synth_sub_drop(1.10, 98.0, 36.0, amp=0.56), stop_w[1])
        bed += _synth_drum_groove(total_s, t_drop, bpm=130.0, stop_window=stop_w, style="baile", amp=0.30)
        bed += _synth_bassline(total_s, t_drop, [55.0, 58.27, 65.41], bpm=130.0, amp=0.30, stop_window=stop_w)
        bed += _synth_chord_progression(total_s, t_drop, [[164.81, 246.94, 329.63], [174.61, 261.63, 349.23]], chord_dur_s=1.85, amp=0.20, lpf_hz=2300.0)
        _place(bed, _synth_airhorn((0.18,), amp=0.32), max(0.0, cue_spans[-1][1] - 0.10))

    elif kind == "cdr_plantao":
        # Act 1: Radio dial tuning scan + urgent siren blip
        _place(bed, _synth_radio_tuning(0.95, amp=0.34), 0.0)
        _place(bed, _synth_siren_whoop(0.55, amp=0.28), max(0.0, cue_spans[0][0] - 0.25))
        _place(bed, _synth_sub_drop(0.95, 86.0, 36.0, amp=0.45), cue_spans[0][0])
        # Cartoon boing + scratch interrupting phone caller panic
        _place(bed, _synth_cartoon_boing(0.42, amp=0.38), max(0.0, cue_spans[1][1] - 0.05))
        _place(bed, _synth_record_scratch(0.38, amp=0.52), max(0.0, cue_spans[2][1] - 0.06))
        # Act 2: High-energy 122 BPM Jovem Pan FM pop-dance groove!
        t_party = cue_spans[3][0] - 0.12
        _place(bed, _synth_riser(0.50, 320.0, 7400.0, amp=0.32), max(0.0, t_party - 0.45))
        _place(bed, _synth_sub_drop(1.05, 98.0, 36.0, amp=0.52), t_party)
        _place(bed, _synth_chime(t_party, total_n, [880.0, 1108.73, 1318.51, 1760.0], amp=0.20), 0.0)
        chords = [[220.0, 261.63, 329.63, 440.0], [174.61, 220.0, 261.63, 349.23], [196.0, 261.63, 329.63, 392.0], [196.0, 246.94, 293.66, 392.0]]
        bed += _synth_chord_progression(total_s, t_party, chords, chord_dur_s=1.96, amp=0.28, lpf_hz=3300.0)
        bed += _synth_bassline(total_s, t_party, [110.0, 87.31, 98.0, 98.0], bpm=122.0, amp=0.28)
        bed += _synth_drum_groove(total_s, t_party, bpm=122.0, style="fm_rock", amp=0.28)
        _place(bed, _synth_laser_zap(0.30, amp=0.34), max(0.0, cue_spans[-1][1] - 0.05))

    elif kind == "afterhours_drop":
        # Act 1: Dark solemn trailer drone -> scratch!
        t_cut = cue_spans[0][1] - 0.03
        _place(
            bed,
            _synth_chord_progression(t_cut, 0.0, [[110.0, 164.81, 220.0]], chord_dur_s=t_cut, amp=0.24, lpf_hz=1200.0),
            0.0,
        )
        _place(bed, _synth_sub_drop(1.10, 78.0, 32.0, amp=0.45), 0.15)
        _place(bed, _synth_record_scratch(0.42, amp=0.60), max(0.0, t_cut - 0.06))
        _place(bed, _synth_laser_zap(0.32, amp=0.38), cue_spans[1][0] - 0.05)
        # Act 2: Riser + Siren + Full 124 BPM Club House Explosion!
        t_club = cue_spans[2][0] - 0.08
        _place(bed, _synth_riser(0.65, 280.0, 7800.0, amp=0.36), max(0.0, t_club - 0.60))
        _place(bed, _synth_siren_whoop(0.45, amp=0.26), max(0.0, t_club - 0.25))
        _place(bed, _synth_sub_drop(1.15, 95.0, 35.0, amp=0.58), t_club)
        stop_w = (max(t_club + 1.0, cue_spans[-1][0] - 0.60), cue_spans[-1][0])
        _place(bed, _synth_reverse_cymbal(0.55, amp=0.28), max(0.0, stop_w[1] - 0.55))
        _place(bed, _synth_sub_drop(1.15, 96.0, 34.0, amp=0.58), stop_w[1])
        chords = [[164.81, 246.94, 329.63, 392.0], [196.0, 261.63, 329.63, 493.88], [196.0, 246.94, 293.66, 392.0], [146.83, 220.0, 293.66, 369.99]]
        bed += _synth_chord_progression(total_s, t_club, chords, chord_dur_s=1.93, amp=0.28, lpf_hz=3100.0)
        bed += _synth_bassline(total_s, t_club, [82.41, 65.41, 98.0, 73.42], bpm=124.0, amp=0.30, stop_window=stop_w)
        bed += _synth_drum_groove(total_s, t_club, bpm=124.0, stop_window=stop_w, style="club", amp=0.30)
        _place(bed, _synth_airhorn((0.14, 0.35), gap_s=0.06, amp=0.38), max(0.0, cue_spans[-1][1] - 0.08))

    elif kind == "forro_190":
        # Act 1: Phone ring x2 -> sad Rhodes while caller cries -> boing + scratch!
        _place(bed, _synth_phone_ring(rings=2, amp=0.30), 0.0)
        t_boing = cue_spans[1][1] - 0.04
        _place(bed, _synth_cartoon_boing(0.42, amp=0.40), max(0.0, t_boing - 0.04))
        _place(bed, _synth_record_scratch(0.36, amp=0.50), t_boing + 0.14)
        # Act 2: Festive 128 BPM road party groove after co-host roast
        t_party = cue_spans[3][0] - 0.10
        _place(bed, _synth_airhorn((0.12, 0.28), gap_s=0.06, amp=0.36), max(0.0, t_party - 0.48))
        _place(bed, _synth_chime(t_party, total_n, [587.33, 739.99, 880.0, 1174.66], amp=0.20), 0.0)
        chords = [[146.83, 220.0, 293.66, 369.99], [110.0, 164.81, 220.0, 277.18], [196.0, 246.94, 293.66, 392.0]]
        bed += _synth_chord_progression(total_s, t_party, chords, chord_dur_s=1.87, amp=0.27, lpf_hz=2800.0)
        bed += _synth_bassline(total_s, t_party, [73.42, 55.0, 98.0], bpm=128.0, amp=0.27)
        bed += _synth_drum_groove(total_s, t_party, bpm=128.0, style="fm_rock", amp=0.25)

    elif kind == "subzero_robo":
        # Act 1: Sci-fi car AI cabin hum + chime -> laser zap -> HEAVY 140 BPM Wobble Drop!
        _place(bed, _synth_chime(0.05, total_n, [660.0, 880.0], amp=0.16), 0.0)
        t_zap = cue_spans[0][1] - 0.04
        _place(bed, _synth_laser_zap(0.38, f_hi=5200.0, f_lo=140.0, amp=0.44), max(0.0, t_zap - 0.04))
        t_drop = cue_spans[2][0] - 0.05
        _place(bed, _synth_riser(0.55, 190.0, 6200.0, amp=0.36), max(0.0, t_drop - 0.50))
        _place(bed, _synth_sub_drop(1.40, 88.0, 30.0, amp=0.62), max(0.0, t_drop))
        wob_dur = max(1.0, total_s - t_drop)
        _place(bed, _synth_dubstep_wobble(wob_dur, f_bass=55.0, bpm=140.0, amp=0.42), max(0.0, t_drop))
        bed += _synth_drum_groove(total_s, t_drop, bpm=140.0, style="80s", amp=0.30)
        _place(bed, _synth_sub_drop(1.10, 92.0, 32.0, amp=0.58), max(0.0, cue_spans[-1][0] - 0.03))

    elif kind == "rewind_discada":
        # Act 1: 56k dial-up modem screech -> mom yelling -> scratch + real laugh!
        _place(bed, _synth_dialup_modem(max(1.25, cue_spans[0][0] + 0.15), amp=0.30), 0.0)
        t_cut = cue_spans[1][1] - 0.03
        _place(bed, _synth_record_scratch(0.42, amp=0.58), max(0.0, t_cut - 0.06))
        _place_laugh("ela_gargalhada.wav", cue_spans[1][1] + 0.05, amp=0.66, pan=0.25)
        # Act 2: Real 80s/90s hit medley! ABBA -> laser -> AC/DC + DJ
        t_hits = cue_spans[2][0] - 0.15
        d1 = max(1.6, min(3.2, (cue_spans[2][1] - cue_spans[2][0]) * 0.52))
        s_abba = _song(r"02_Rewind_80_90\Abba - dancing queen.mp3", start_s=34.0, dur_s=d1 + 0.25, amp=0.46)
        s_acdc = _song(r"02_Rewind_80_90\AC-DC - Highway to Hell.mp3", start_s=48.0, dur_s=max(2.2, total_s - (t_hits + d1) - 0.15), amp=0.46)
        if s_abba is not None:
            _place(bed, s_abba, max(0.0, t_hits))
        else:
            bed += _synth_chord_progression(total_s, max(0.0, t_hits), [[146.83, 220.0, 261.63, 349.23]], chord_dur_s=1.8, amp=0.26)
        _place(bed, _synth_laser_zap(0.30, amp=0.38), max(0.0, t_hits + d1 - 0.06))
        if s_acdc is not None:
            _place(bed, s_acdc, max(0.0, t_hits + d1))
        _place(bed, _synth_chime(cue_spans[-1][0], total_n, [523.25, 659.25, 783.99], amp=0.18), 0.0)

    elif kind == "rewind_k7":
        # Act 1: Tape rewind + chorus of Time of My Life interrupted by DJ + airhorn!
        _place(bed, _synth_tape_rewind(0.62, amp=0.38), 0.0)
        t_chorus = cue_spans[0][0] - 0.08
        t_stop = cue_spans[1][1] - 0.04
        s_time = _song(r"02_Rewind_80_90\Bill Medley & Jennifer Warnes - (I've Had) The Time of My Life.mp3", start_s=72.0, dur_s=max(1.5, t_stop - t_chorus), amp=0.48)
        if s_time is not None:
            _place(bed, s_time, max(0.0, t_chorus))
        _place(bed, _synth_airhorn((0.14, 0.28), gap_s=0.06, amp=0.34), max(0.0, cue_spans[1][0] - 0.04))
        # Tape stop + scratch + laughing duo!
        _place(bed, _synth_record_scratch(0.40, amp=0.58), max(0.0, t_stop - 0.05))
        _place_laugh("ele_gargalhada.wav", cue_spans[1][1] + 0.06, amp=0.66, pan=-0.30)
        _place_laugh("ela_risada.wav", cue_spans[1][1] + 0.36, amp=0.64, pan=0.34)
        # Act 2: Warm 80s synthwave + gated snare groove
        t_80s = cue_spans[2][0] - 0.12
        chords = [[146.83, 220.0, 261.63, 349.23], [174.61, 233.08, 293.66, 349.23], [196.0, 261.63, 329.63, 392.0]]
        bed += _synth_chord_progression(total_s, max(0.0, t_80s), chords, chord_dur_s=2.0, amp=0.28, lpf_hz=2400.0)
        bed += _synth_bassline(total_s, max(0.0, t_80s), [73.42, 116.54, 98.0], bpm=108.0, amp=0.26)
        bed += _synth_drum_groove(total_s, max(0.0, t_80s), bpm=108.0, style="80s", amp=0.25)

    elif kind == "brasilidades_churrasco":
        # Act 1: Bete Balanco rock BR -> boing -> WhatsApp uncle joke + laughs!
        t_act1_end = cue_spans[0][1] + 0.06
        s_bete = _song(r"05_Brasilidades_FM\Barão Vermelho - Bete Balanço.mp3", start_s=38.0, dur_s=max(1.8, t_act1_end), amp=0.45)
        if s_bete is not None:
            _place(bed, s_bete, 0.0)
        _place(bed, _synth_cartoon_boing(0.42, amp=0.38), max(0.0, cue_spans[0][1] - 0.04))
        _place_laugh("ela_gargalhada.wav", cue_spans[1][1] + 0.04, amp=0.64, pan=0.28)
        _place_laugh("ele_risadinha.wav", cue_spans[1][1] + 0.30, amp=0.60, pan=-0.30)
        # Act 2: Laser -> Capital Inicial driving acoustic groove + finale!
        t_act2 = cue_spans[2][0] - 0.12
        _place(bed, _synth_laser_zap(0.32, amp=0.36), max(0.0, t_act2 - 0.15))
        s_cap = _song(r"05_Brasilidades_FM\Capital Inicial - À Sua Maneira.mp3", start_s=45.0, dur_s=max(2.0, total_s - t_act2 - 0.10), amp=0.46)
        if s_cap is not None:
            _place(bed, s_cap, max(0.0, t_act2))
        else:
            bed += _synth_chord_progression(total_s, max(0.0, t_act2), [[196.0, 246.94, 293.66, 369.99]], chord_dur_s=2.0, amp=0.26, epiano=True)

    elif kind == "modo_foco_personal":
        # Act 1: Sleepy Rhodes while couch potato makes excuses -> GYM WHISTLE + SCRATCH!
        t_whistle = cue_spans[0][1] - 0.04
        _place(
            bed,
            _synth_chord_progression(max(1.2, t_whistle), 0.0, [[130.81, 196.0, 246.94, 311.13]], chord_dur_s=2.5, amp=0.24, lpf_hz=1400.0, epiano=True),
            0.0,
        )
        _place(bed, _synth_gym_whistle(0.55, amp=0.40), max(0.0, t_whistle - 0.04))
        _place(bed, _synth_record_scratch(0.34, amp=0.52), t_whistle + 0.25)
        # Act 2: Siren -> Real Afrojack EDM gym banger + laugh + final hype!
        t_gym = cue_spans[1][0] - 0.08
        _place(bed, _synth_siren_whoop(0.45, amp=0.26), max(0.0, t_gym - 0.12))
        _place(bed, _synth_sub_drop(1.10, 102.0, 36.0, amp=0.56), max(0.0, t_gym))
        s_afro = _song(r"07_Modo_Foco\Afrojack - Rock The House.mp3", start_s=60.0, dur_s=max(2.0, total_s - t_gym - 0.12), amp=0.46)
        if s_afro is not None:
            _place(bed, s_afro, max(0.0, t_gym))
        else:
            bed += _synth_drum_groove(total_s, max(0.0, t_gym), bpm=136.0, style="club", amp=0.28)
        _place_laugh("ela_risada.wav", cue_spans[2][1] + 0.04, amp=0.62, pan=0.28)
        _place(bed, _synth_airhorn((0.16,), amp=0.34), max(0.0, cue_spans[-1][0] - 0.08))

    elif kind == "estudio_pombos":
        # Act 1: Spooky X-Files pad under deep conspiracy voice -> sudden silence + laughs!
        t_cut = cue_spans[0][1] + 0.04
        _place(
            bed,
            _synth_chord_progression(max(1.2, t_cut), 0.0, [[110.0, 130.81, 164.81, 246.94]], chord_dur_s=2.4, amp=0.25, lpf_hz=1500.0),
            0.0,
        )
        _place(bed, _synth_sub_drop(1.10, 74.0, 32.0, amp=0.38), 0.10)
        _place_laugh("ela_gargalhada.wav", cue_spans[0][1] + 0.08, amp=0.64, pan=-0.32)
        _place_laugh("ele_gargalhada.wav", cue_spans[0][1] + 0.34, amp=0.66, pan=0.32)
        # Act 2: Boing + warm studio Rhodes podcast groove
        _place(bed, _synth_cartoon_boing(0.42, amp=0.38), max(0.0, cue_spans[1][1] - 0.04))
        t_talk = cue_spans[2][0] - 0.15
        _place(bed, _synth_chime(t_talk, total_n, [440.0, 554.37, 659.25, 830.61], amp=0.20), 0.0)
        chords = [[110.0, 164.81, 220.0, 277.18, 329.63], [146.83, 220.0, 277.18, 329.63]]
        bed += _synth_chord_progression(total_s, max(0.0, t_talk), chords, chord_dur_s=2.4, amp=0.27, lpf_hz=2600.0, epiano=True)

    elif kind == "balada_lista":
        # Act 1: Muffled outside-the-club thump (LPF 360 Hz) during bouncer rejection
        t_open = cue_spans[1][0] - 0.06
        s_muffled = _song(r"09_Balada_VIP\David Guetta feat. Nicki Minaj & Afrojack - Hey Mama (DISTO Remix).mp3", start_s=45.0, dur_s=max(1.5, t_open), amp=0.40, lpf_hz=360.0)
        if s_muffled is not None:
            _place(bed, s_muffled, 0.0)
        _place(bed, _synth_record_scratch(0.40, amp=0.58), max(0.0, cue_spans[0][1] - 0.04))
        _place(bed, _synth_laser_zap(0.32, amp=0.40), max(0.0, t_open - 0.04))
        # Act 2: Doors fly open -> 3x Airhorn + Full unfiltered EDM explosion!
        t_boom = cue_spans[2][0] - 0.08
        _place(bed, _synth_airhorn((0.13, 0.13, 0.38), gap_s=0.06, amp=0.40), max(0.0, t_boom - 0.65))
        _place(bed, _synth_sub_drop(1.20, 96.0, 34.0, amp=0.60), max(0.0, t_boom))
        s_full = _song(r"09_Balada_VIP\David Guetta feat. Nicki Minaj & Afrojack - Hey Mama (DISTO Remix).mp3", start_s=55.0, dur_s=max(2.0, total_s - t_boom - 0.10), amp=0.48)
        if s_full is not None:
            _place(bed, s_full, max(0.0, t_boom))
        else:
            bed += _synth_drum_groove(total_s, max(0.0, t_boom), bpm=128.0, style="club", amp=0.30)

    elif kind == "chuva_xtudo":
        # Rain + distant thunder + Alina Baraz Lo-Fi throughout, interrupted gently by bacon joke!
        rng = np.random.default_rng(77)
        rain_l = _butter_bandpass(rng.normal(0.0, 1.0, total_n).astype(np.float32), 260.0, 4100.0, order=2)
        rain_r = _butter_bandpass(rng.normal(0.0, 1.0, total_n).astype(np.float32), 260.0, 4100.0, order=2)
        rain = np.stack([rain_l, rain_r], axis=1)
        rain = rain / (float(np.max(np.abs(rain))) + 1e-6) * 0.14
        bed += rain
        bed += _synth_distant_thunder(total_n, 0.20, amp=0.20)
        s_lofi = _song(r"11_Chuva_e_Madrugada\Alina Baraz & Galimatias - Can I (Ekali Remix).mp3", start_s=36.0, dur_s=max(4.0, total_s - 0.25), amp=0.42)
        if s_lofi is not None:
            _place(bed, s_lofi, 0.10)
        _place(bed, _synth_record_scratch(0.28, amp=0.38), max(0.0, cue_spans[0][1] - 0.03))
        _place_laugh("ele_risadinha.wav", cue_spans[1][1] + 0.04, amp=0.60, pan=-0.28)
        _place_laugh("ela_risada.wav", cue_spans[1][1] + 0.30, amp=0.60, pan=0.30)

    elif kind == "forro_bluetooth":
        # Act 1: Bluetooth chime -> car AI leak -> panicked driver -> laughs!
        _place(bed, _synth_bluetooth_chime(amp=0.34), 0.0)
        t_pan = cue_spans[0][1] - 0.04
        _place(bed, _synth_record_scratch(0.38, amp=0.54), max(0.0, t_pan - 0.04))
        _place(bed, _synth_cartoon_boing(0.40, amp=0.36), max(0.0, cue_spans[1][1] - 0.04))
        _place_laugh("ela_gargalhada.wav", cue_spans[1][1] + 0.08, amp=0.64, pan=-0.30)
        _place_laugh("ele_gargalhada.wav", cue_spans[1][1] + 0.32, amp=0.64, pan=0.32)
        # Act 2: Airhorn + Chicabana Camaro Amarelo explosion!
        t_forro = cue_spans[3][0] - 0.10
        _place(bed, _synth_airhorn((0.12, 0.30), gap_s=0.06, amp=0.38), max(0.0, t_forro - 0.45))
        s_camaro = _song(r"10_Forro_e_Sertanejo\Chicabana - Camaro Amarelo.mp3", start_s=36.0, dur_s=max(2.0, total_s - t_forro - 0.10), amp=0.48)
        if s_camaro is not None:
            _place(bed, s_camaro, max(0.0, t_forro))
        else:
            bed += _synth_drum_groove(total_s, max(0.0, t_forro), bpm=128.0, style="fm_rock", amp=0.27)

    elif kind == "baile_criador_kevin":
        # Act 1: Emergency studio takeover by the creator! Siren + booming trailer -> scratch + laser + laugh + 3x airhorn
        _place(bed, _synth_siren_whoop(0.58, amp=0.30), 0.0)
        _place(bed, _synth_sub_drop(1.10, 92.0, 34.0, amp=0.52), max(0.0, cue_spans[0][0] - 0.04))
        _place(bed, _synth_record_scratch(0.42, amp=0.60), max(0.0, cue_spans[0][1] - 0.05))
        _place(bed, _synth_laser_zap(0.32, amp=0.40), max(0.0, cue_spans[1][0] - 0.08))
        _place_laugh("ele_gargalhada.wav", cue_spans[1][1] + 0.04, amp=0.66, pan=-0.28)
        _place(bed, _synth_airhorn((0.13, 0.13, 0.42), gap_s=0.06, amp=0.42), max(0.0, cue_spans[1][1] + 0.35))
        # Act 2: 130 BPM Baile Tamborzão explosion -> dramatic beat-stop before "Agora vai tocar uma pedrada!"
        t_drop = cue_spans[2][0] - 0.10
        _place(bed, _synth_sub_drop(1.15, 100.0, 35.0, amp=0.58), max(0.0, t_drop))
        stop_w = (max(t_drop + 0.8, cue_spans[3][0] - 0.58), cue_spans[3][0])
        _place(bed, _synth_reverse_cymbal(0.55, amp=0.28), max(0.0, stop_w[1] - 0.55))
        _place(bed, _synth_sub_drop(1.20, 98.0, 34.0, amp=0.60), stop_w[1])
        bed += _synth_drum_groove(total_s, max(0.0, t_drop), bpm=130.0, stop_window=stop_w, style="baile", amp=0.30)
        bed += _synth_bassline(total_s, max(0.0, t_drop), [55.0, 58.27, 65.41], bpm=130.0, amp=0.30, stop_window=stop_w)
        bed += _synth_chord_progression(total_s, max(0.0, t_drop), [[164.81, 246.94, 329.63], [174.61, 261.63, 349.23]], chord_dur_s=1.85, amp=0.22, lpf_hz=2400.0)
        _place(bed, _synth_airhorn((0.14, 0.32), gap_s=0.06, amp=0.34), max(0.0, cue_spans[-1][1] - 0.12))

    return np.clip(bed, -0.95, 0.95).astype(np.float32), np.clip(laughs, -0.95, 0.95).astype(np.float32)


CRAZY_SPOTS: list[CrazySpotSpec] = [
    CrazySpotSpec(
        filename="01_Baile_da_Rua__Interrupcao_Classica.mp3",
        title="Interrupcao Classica - Baile da Rua",
        artist="ViceWaves Radio Show",
        bed_builder="baile_interrupt",
        cues=[
            VoiceCue("Boa tarde, caros ouvintes. Aprecia agora uma suav...", "calma_fake", 0.35, tape_stop_end=True),
            VoiceCue("PARA TUDO! Que sono é esse dentro desse carro?!", "hype_dj", 0.16, stutter=True),
            VoiceCue("Aumenta esse paredão que o asfalto de Vice City pediu grave!", "hype_dj", 0.42),
            VoiceCue("Isso aqui não é elevador não, meu amor!", "deboche_f", 0.12, pan=0.42),
            VoiceCue("Você tá ligado no Baile da Rua!", "hype_dj", 0.62, hook_fx=True),
        ],
    ),
    CrazySpotSpec(
        filename="02_CDR_2000__Plantao_Videoclipe.mp3",
        title="Plantao Videoclipe - CDR 2000",
        artist="ViceWaves Radio Show",
        bed_builder="cdr_plantao",
        cues=[
            VoiceCue("Plantão urgente em Vice City!", "trailer_deus", 0.72),
            VoiceCue("Câmeras flagraram você cantando no semáforo achando que tá gravando videoclipe!", "deboche_f", 0.14),
            VoiceCue("Ei, o vidro tava fechado, eu juro que ninguém viu!", "ouvinte_tel", 0.24, pan=-0.38),
            VoiceCue("SOLTA o som no máximo porque só toca clássica pesada!", "hype_dj", 0.36, stutter=True),
            VoiceCue("Direto da CD-R Dois Mil!", "hype_dj", 0.16, hook_fx=True),
        ],
    ),
    CrazySpotSpec(
        filename="03_Afterhours__Cade_o_Drop.mp3",
        title="Cade o Drop - Afterhours",
        artist="ViceWaves Radio Show",
        bed_builder="afterhours_drop",
        cues=[
            VoiceCue("Num mundo onde pessoas responsáveis dormem às dez da noite...", "trailer_deus", 0.35, tape_stop_end=True),
            VoiceCue("Dormir o quê?! Cadê o grave, meu patrão?!", "maluco_mega", 0.20, pan=0.35),
            VoiceCue("ACORDA Vice City que a pista acabou de explodir!", "hype_dj", 0.32, stutter=True),
            VoiceCue("Acelera sem olhar pro relógio!", "deboche_f", 0.12, pan=-0.35),
            VoiceCue("Afterhours!", "hype_dj", 0.66, hook_fx=True),
        ],
    ),
    CrazySpotSpec(
        filename="04_Forro_e_Sertanejo__Sofrencia_190.mp3",
        title="Sofrencia 190 - Forro e Sertanejo",
        artist="ViceWaves Radio Show",
        bed_builder="forro_190",
        cues=[
            VoiceCue("Alô rádio?! Ela visualizou minha mensagem e não respondeu!", "ouvinte_tel", 1.15, pan=-0.35),
            VoiceCue("Ixi, mais um soldado abatido no trânsito! Chama o guincho emocional!", "deboche_f", 0.14, pan=0.32),
            VoiceCue("Chora não bebê, abre a janela e solta o modão no talo!", "hype_dj", 0.45),
            VoiceCue("Forró e Sertanejo! É festa na estrada!", "hype_dj", 0.18, hook_fx=True),
        ],
    ),
    CrazySpotSpec(
        filename="05_SubZero_140__Aviso_de_Parachoque.mp3",
        title="Aviso de Parachoque - SubZero 140",
        artist="ViceWaves Radio Show",
        bed_builder="subzero_robo",
        cues=[
            VoiceCue("Atenção motorista. Nível de grave perigoso. Risco imediato de soltar o para-choque.", "robo_aviso", 0.35),
            VoiceCue("SOLTA o para-choque, solta o retrovisor, solta tudo!", "maluco_mega", 0.22, stutter=True, pan=0.30),
            VoiceCue("Segura esse volante que o sub vai tremer até a pintura!", "trailer_deus", 0.30),
            VoiceCue("SubZero Cento e Quarenta!", "hype_dj", 0.20, hook_fx=True),
        ],
    ),
]

CRAZY_SPOTS_VOL2: list[CrazySpotSpec] = [
    CrazySpotSpec(
        filename="06_Rewind_80_90__Internet_Discada_56k.mp3",
        title="Internet Discada 56k - Rewind 80/90",
        artist="ViceWaves Radio Show",
        bed_builder="rewind_discada",
        cues=[
            VoiceCue("Calma... acho que agora a internet vai conectar...", "ouvinte_tel", 1.25, pan=-0.25),
            VoiceCue("MENINO, TIRA ESSA INTERNET QUE EU PRECISO USAR O TELEFONE!", "mae_brava", 0.16, tape_stop_end=True, pan=0.35),
            VoiceCue("ENQUANTO a discada conecta, a gente já tocou três clássicos!", "hype_dj", 1.25, stutter=True),
            VoiceCue("Rewind Oitenta e Noventa!", "hype_dj", 0.18, hook_fx=True),
        ],
    ),
    CrazySpotSpec(
        filename="07_Rewind_80_90__Locutor_Chato_K7.mp3",
        title="Locutor Chato na Fita K7 - Rewind 80/90",
        artist="ViceWaves Radio Show",
        bed_builder="rewind_k7",
        cues=[
            VoiceCue("Lembra quando a gente gravava a rádio inteira na fita cassete?", "deboche_f", 0.72),
            VoiceCue("E O LOCUTOR CHATO FALAVA EM CIMA DO REFRÃO?!", "hype_dj", 0.08, tape_stop_end=True),
            VoiceCue("Pois é, agora os chatos somos nós! E rebobina pra não pagar multa na locadora!", "deboche_f", 1.25, pan=0.25),
            VoiceCue("Aperta o REC na Rewind Oitenta e Noventa!", "hype_dj", 0.20, hook_fx=True),
        ],
    ),
    CrazySpotSpec(
        filename="08_Brasilidades_FM__Churrasco_de_Domingo.mp3",
        title="Churrasco de Domingo - Brasilidades FM",
        artist="ViceWaves Radio Show",
        bed_builder="brasilidades_churrasco",
        cues=[
            VoiceCue("Domingo combina com música boa, cerveja gelada e respeito!", "hype_dj", 0.90),
            VoiceCue("E com seu tio mandando bom dia com figurinha de girassol no grupo!", "deboche_f", 0.22, pan=0.30),
            VoiceCue("BOTA a picanha na grelha e aumenta o som do carro!", "hype_dj", 1.20, stutter=True),
            VoiceCue("Brasilidades FM!", "hype_dj", 0.18, hook_fx=True),
        ],
    ),
    CrazySpotSpec(
        filename="09_Modo_Foco__Personal_Surtado.mp3",
        title="Personal Surtado - Modo Foco",
        artist="ViceWaves Radio Show",
        bed_builder="modo_foco_personal",
        cues=[
            VoiceCue("Ai, acho que hoje eu vou faltar no treino e ficar vendo vídeo no celular...", "ouvinte_tel", 0.35, tape_stop_end=True, pan=-0.30),
            VoiceCue("LARGA ESSE CELULAR, FRANGO! BORA! MAIS CINCO REPETIÇÕES!", "personal_surtado", 0.38, stutter=True),
            VoiceCue("Ninguém respeita o dia de descanso nesse lugar!", "deboche_f", 0.18, pan=0.32),
            VoiceCue("SEM DESCULPA! MODO FOCO!", "hype_dj", 1.05, hook_fx=True),
        ],
    ),
    CrazySpotSpec(
        filename="10_Estudio_Talk__Grupo_da_Familia.mp3",
        title="Grupo da Familia - Estudio Talk",
        artist="ViceWaves Radio Show",
        bed_builder="estudio_pombos",
        cues=[
            VoiceCue("E se eu te disser... que os pombos de Vice City são drones do governo recarregando nos fios de luz?", "trailer_deus", 0.38),
            VoiceCue("Mano, você tirou essa teoria do grupo da família, né?!", "deboche_f", 1.30, pan=0.28),
            VoiceCue("As conversas mais sérias... e as mais absurdas também! Estúdio Talk!", "hype_dj", 0.30, hook_fx=True),
        ],
    ),
    CrazySpotSpec(
        filename="11_Balada_VIP__Nome_na_Lista.mp3",
        title="Nome na Lista - Balada VIP",
        artist="ViceWaves Radio Show",
        bed_builder="balada_lista",
        cues=[
            VoiceCue("Opa, campeão. Nome na lista? Com essa carinha de quem dorme às nove... não entra não.", "seguranca_vip", 0.55, tape_stop_end=True, pan=-0.22),
            VoiceCue("QUE LISTA O QUÊ?! O DONO DA FESTA ACABOU DE CHEGAR!", "maluco_mega", 0.25, stutter=True, pan=0.32),
            VoiceCue("Pista liberada! BALADA VIP!", "hype_dj", 0.48, hook_fx=True),
        ],
    ),
    CrazySpotSpec(
        filename="12_Chuva_e_Madrugada__Filosofia_XTudo.mp3",
        title="Filosofia do Xis-Tudo - Chuva e Madrugada",
        artist="ViceWaves Radio Show",
        bed_builder="chuva_xtudo",
        cues=[
            VoiceCue("Três da manhã... a chuva cai no para-brisa... e você reflete sobre os mistérios do universo...", "calma_fake", 0.50),
            VoiceCue("Na real eu tô pensando num xis-tudo com bastante bacon e batata frita!", "ouvinte_tel", 0.28, pan=-0.30),
            VoiceCue("Também vale. Passa no drive-thru e curte a Chuva e Madrugada.", "deboche_f", 1.20, pan=0.20),
        ],
    ),
    CrazySpotSpec(
        filename="13_Forro_e_Sertanejo__Bluetooth_Traira.mp3",
        title="Bluetooth Traira - Forro e Sertanejo",
        artist="ViceWaves Radio Show",
        bed_builder="forro_bluetooth",
        cues=[
            VoiceCue("Bluetooth conectado. Tocando: playlist chorando pela ex no volume máximo.", "robo_aviso", 0.58),
            VoiceCue("NÃO! DESLIGA! TÁ TODO MUNDO NA RUA OUVINDO!", "ouvinte_tel", 0.16, pan=-0.35),
            VoiceCue("Tarde demais, campeão! Agora assume a sofrência com orgulho!", "deboche_f", 1.30, pan=0.30),
            VoiceCue("Forró e Sertanejo! Sofre, mas sofre estiloso!", "hype_dj", 0.42, hook_fx=True),
        ],
    ),
    CrazySpotSpec(
        filename="14_Baile_da_Rua__Pedrada_do_Criador__Pra_Inveja_e_Tchau.mp3",
        title="Pedrada do Criador - Baile da Rua",
        artist="ViceWaves Radio Show",
        bed_builder="baile_criador_kevin",
        cues=[
            VoiceCue("Atenção, Baile da Rua... o dono da rádio acabou de invadir o estúdio!", "trailer_deus", 0.45, tape_stop_end=True),
            VoiceCue("Ôpa, libera o som que ele mandou avisar: essa próxima aqui é uma das preferidas do criador!", "deboche_f", 0.25, pan=0.28),
            VoiceCue("AUMENTA esse volume no máximo, fecha a cara pro recalque!", "maluco_mega", 1.15, stutter=True, pan=-0.22),
            VoiceCue("Agora vai tocar uma pedrada! MC Kevin e MC Davi... Pra Inveja é Tchau!", "hype_dj", 0.62, hook_fx=True),
        ],
    ),
]

ALL_CRAZY_SPOTS: list[CrazySpotSpec] = CRAZY_SPOTS + CRAZY_SPOTS_VOL2


def render_crazy_spot(ffmpeg_exe: str, spec: CrazySpotSpec, out_dir: Path) -> Path:
    out_dir.mkdir(parents=True, exist_ok=True)
    dest = out_dir / spec.filename
    with tempfile.TemporaryDirectory(prefix="vw_louca_") as td:
        tdir = Path(td)
        clips: list[np.ndarray] = []
        for idx, cue in enumerate(spec.cues):
            clip = _synthesize_persona_clip(ffmpeg_exe, cue.text, cue.persona, tdir, f"cue{idx}")
            if cue.stutter:
                clip = _apply_stutter_chop(clip, chop_ms=112.0, repeats=3)
            if cue.tape_stop_end:
                clip = _apply_tape_stop_voice(clip, tail_s=0.36)
            if abs(cue.pan) > 0.01:
                clip = _pan_stereo(clip, cue.pan)
            if cue.hook_fx:
                clip = _apply_hook_doubler(clip, tail_s=1.40, mix=0.32)
                clip, _ = _apply_tail_pingpong_echo(clip, delay_ms=232.0, echo_mix=0.92)
            clips.append(clip)

        # Lay out voice cues chronologically using gap_after_prev_s
        cursor_s = 0.0
        cue_spans: list[tuple[float, float]] = []
        for cue, clip in zip(spec.cues, clips):
            start_s = max(0.0, cursor_s + cue.gap_after_prev_s)
            end_s = start_s + len(clip) / SR
            cue_spans.append((start_s, end_s))
            cursor_s = end_s

        total_s = cursor_s + 1.65
        total_n = int(total_s * SR)

        bed, laughs = _build_crazy_bed(spec.bed_builder, total_s, cue_spans, ffmpeg_exe)
        bed = bed[:total_n]
        laughs = laughs[:total_n]

        voice_dry = laughs.copy()
        for clip, (start_s, _) in zip(clips, cue_spans):
            _place(voice_dry, clip, start_s)

        voice_wet = _stereo_plate_reverb(voice_dry, wet=0.21, predelay_ms=22.0)[:total_n]

        duck = _sidechain_duck_envelope(voice_wet, duck_floor=0.40)
        bed *= duck[:, None]
        bed *= _env_fade(total_n, attack_s=0.015, release_s=0.65)[:, None]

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


def main() -> int:
    parser = argparse.ArgumentParser(description="ViceWaves — Estúdio de Vinhetas Loucas Não-Lineares")
    parser.add_argument("--out-dir", type=Path, default=DEFAULT_CRAZY_DIR, help="Pasta de destino dos MP3s")
    parser.add_argument(
        "--vol",
        choices=("1", "2", "all"),
        default="all",
        help="Qual lote gerar: 1 (01..05), 2 (06..14), ou all (todos)",
    )
    parser.add_argument(
        "--only",
        type=str,
        default=None,
        help="Filtra por trecho do nome do arquivo (ex: Pedrada_do_Criador)",
    )
    args = parser.parse_args()

    if args.vol == "1":
        specs = CRAZY_SPOTS
    elif args.vol == "2":
        specs = CRAZY_SPOTS_VOL2
    else:
        specs = ALL_CRAZY_SPOTS

    if args.only:
        needle = args.only.lower()
        specs = [s for s in specs if needle in s.filename.lower()]
        if not specs:
            raise SystemExit(f"Nenhuma vinheta encontrada contendo: {args.only}")

    ffmpeg_exe, _ = find_ffmpeg_pair()
    for idx, spec in enumerate(specs, start=1):
        print(f"[{idx}/{len(specs)}] Produzindo: {spec.filename}...", flush=True)
        out_path = render_crazy_spot(ffmpeg_exe, spec, args.out_dir)
        print(f"  [OK] {out_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
