"""ViceWaves — Formatos Totalmente Diferentes e Criativos de Vinhetas.

8 estruturas inéditas de rádio estilo GTA / Pânico / comercial pirata:
1. GPS Surtado (Waze perdendo a paciência ao vivo no carro)
2. Repórter no Helicóptero (ao vivo na perseguição policial — gatilho Wanted)
3. Comercial de Oficina Suspeita (Tião do Turbo + aviso legal em velocidade 2x)
4. Horóscopo Sincerão da Madrugada (Astróloga mística sem filtro — gatilho Night)
5. Radar de Velocidade / Foto 3x4 (flash + narrador de futebol — gatilho HighSpeed)
6. Áudio da Vó no WhatsApp (netinho no carona + violão raiz)
7. Zapping Caótico de 4 Estações (troca frenética de hits reais + locutor perdido)
8. Terapia / Novela do Casal no Carro (L/R stereo ping-pong no sofá sobre rodas)
"""

from __future__ import annotations

import argparse
import asyncio
import dataclasses
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

from vinheta_louca import (  # noqa: E402
    PERSONAS,
    STATIONS_ROOT,
    VoicePersona,
    _apply_stutter_chop,
    _apply_tape_stop_voice,
    _load_audio_clip,
    _load_laugh,
    _pan_stereo,
    _synth_airhorn,
    _synth_laser_zap,
    _synth_radio_tuning,
    _synth_record_scratch,
    _synth_siren_whoop,
    _tts_edge_to_mp3,
)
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
    _synth_chime,
    _synth_chord_progression,
    _synth_drum_groove,
    _synth_sub_drop,
    _trim_voice_tail,
    _write_wav_float32,
    find_ffmpeg_pair,
)

DEFAULT_FORMAT_DIR = Path(
    r"C:\Jogos_C\GTA_VI_Vodka\scripts\vicewaves_stations\.preview_vinhetas_formatos"
)


# ---------------------------------------------------------------------------
# 1. Specialized Comedy & Foley SFX Synthesizers
# ---------------------------------------------------------------------------


def _synth_gps_chime(amp: float = 0.34) -> np.ndarray:
    """Crisp 2-tone Waze/GPS chime (880 Hz -> 1175 Hz)."""
    n = int(0.45 * SR)
    out = np.zeros((n, 2), dtype=np.float32)
    for i, f in enumerate((880.0, 1174.66)):
        dur = 0.20
        ln = int(dur * SR)
        t = np.linspace(0.0, dur, ln, dtype=np.float64)
        tone = (np.sin(2.0 * np.pi * f * t) + 0.18 * np.sin(4.0 * np.pi * f * t)) * np.minimum(1.0, t / 0.006) * np.exp(-t * 11.0)
        _place(out, np.stack([tone, tone], axis=1).astype(np.float32) * amp, i * 0.11)
    return out


def _synth_tire_screech(dur_s: float = 0.65, amp: float = 0.36) -> np.ndarray:
    """Resonant sweeping tire skid screech."""
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    rng = np.random.default_rng(303)
    noise = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 1400.0, 4200.0, order=3)
    squeal_f = 1950.0 + 380.0 * np.sin(2.0 * np.pi * 8.0 * t) - 420.0 * (t / dur_s)
    squeal = np.sin(2.0 * np.pi * np.cumsum(squeal_f) / SR) + 0.45 * np.sin(4.0 * np.pi * np.cumsum(squeal_f) / SR)
    mono = (squeal * 0.65 + noise * 0.55) * _env_fade(n, 0.02, 0.12)
    st = _stereo_widen(mono.astype(np.float32), spread_ms=6.0, width=0.65)
    pk = float(np.max(np.abs(st))) + 1e-6
    return _stereo_plate_reverb((st / pk * amp).astype(np.float32), wet=0.20)[:n]


def _synth_blinker(clicks: int = 4, interval_s: float = 0.38, amp: float = 0.28) -> np.ndarray:
    """Rhythmic car turn-signal tick-tock clicks."""
    total_s = clicks * interval_s + 0.15
    n = int(total_s * SR)
    out = np.zeros((n, 2), dtype=np.float32)
    for c in range(clicks):
        ln = int(0.028 * SR)
        t = np.linspace(0.0, 0.028, ln, dtype=np.float64)
        f = 1350.0 if c % 2 == 0 else 980.0
        tok = np.sin(2.0 * np.pi * f * t) * np.exp(-t * 170.0) * amp
        _place(out, np.stack([tok, tok], axis=1).astype(np.float32), c * interval_s)
    return out


def _synth_helicopter_rotor(dur_s: float = 12.0, amp: float = 0.22) -> np.ndarray:
    """Pulsing 13 Hz helicopter rotor thump + turbine air rush."""
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    rng = np.random.default_rng(911)
    blade = 0.5 - 0.5 * np.cos(2.0 * np.pi * 12.8 * t)
    wind = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 95.0, 950.0, order=2)
    thump = _butter_lowpass(rng.normal(0.0, 1.0, n).astype(np.float32), 140.0, order=2)
    mono = (thump * (blade ** 2.2) * 0.90 + wind * (0.35 + 0.65 * blade) * 0.45) * _env_fade(n, 0.25, 0.45)
    st = _stereo_widen(mono.astype(np.float32), spread_ms=8.0, width=0.55)
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


def _synth_walkie_beep(amp: float = 0.34) -> np.ndarray:
    """Two-way radio squelch + Roger chirp."""
    n = int(0.24 * SR)
    t = np.linspace(0.0, 0.24, n, dtype=np.float64)
    rng = np.random.default_rng(190)
    chirp = np.sin(2.0 * np.pi * 1480.0 * t) * (t < 0.085) * 0.85
    sq = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 1100.0, 4200.0, order=2) * (t >= 0.085) * np.exp(-np.maximum(0.0, t - 0.085) * 28.0)
    mono = (chirp + sq * 0.65).astype(np.float32)
    st = _stereo_widen(mono, spread_ms=3.0, width=0.45)
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


def _synth_engine_rev(dur_s: float = 1.05, amp: float = 0.34) -> np.ndarray:
    """Gritty twin-rev car engine throttle blip for mechanics commercial."""
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    u = t / dur_s
    # Double blip RPM curve
    rpm_hz = 48.0 + 95.0 * np.exp(-((u - 0.28) / 0.14) ** 2) + 125.0 * np.exp(-((u - 0.70) / 0.18) ** 2)
    ph = 2.0 * np.pi * np.cumsum(rpm_hz) / SR
    growl = np.tanh(2.2 * (np.sin(ph) + 0.70 * np.sin(2.0 * ph) + 0.45 * np.sin(3.0 * ph) + 0.25 * np.sin(5.0 * ph)))
    st = _stereo_widen(_butter_lowpass(growl.astype(np.float32), 1600.0, order=2), spread_ms=5.0, width=0.45)
    st *= _env_fade(n, 0.04, 0.16)[:, None]
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


def _synth_harp_sweep(dur_s: float = 1.45, amp: float = 0.28) -> np.ndarray:
    """Dreamy ascending mystical harp shimmer for horoscope."""
    total_n = int(dur_s * SR)
    notes = [293.66, 369.99, 440.0, 554.37, 659.25, 739.99, 880.0, 1108.73, 1318.51]
    out = np.zeros((total_n, 2), dtype=np.float32)
    step_s = (dur_s * 0.58) / len(notes)
    for i, f in enumerate(notes):
        s_idx = int(i * step_s * SR)
        ln = total_n - s_idx
        if ln <= 64:
            break
        t = np.linspace(0.0, ln / SR, ln, dtype=np.float64)
        plk = (np.sin(2.0 * np.pi * f * t) + 0.24 * np.sin(4.0 * np.pi * f * t)) * np.exp(-t * 2.8) * np.minimum(1.0, t / 0.008)
        pan = -0.55 + 1.10 * (i / max(1, len(notes) - 1))
        out[s_idx:, 0] += (plk * float(np.cos((pan + 1.0) * 0.25 * np.pi)) * amp).astype(np.float32)
        out[s_idx:, 1] += (plk * float(np.sin((pan + 1.0) * 0.25 * np.pi)) * amp).astype(np.float32)
    return np.clip(out, -0.95, 0.95).astype(np.float32)


def _synth_camera_flash(amp: float = 0.42) -> np.ndarray:
    """Speed-radar high-speed car whoosh flyby + sharp camera flash pop."""
    dur_s = 0.85
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    rng = np.random.default_rng(135)
    # Flyby pan L -> R
    whoosh_noise = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 240.0, 3200.0, order=2)
    whoosh_env = np.exp(-((t - 0.34) / 0.13) ** 2)
    pan_curve = np.clip((t - 0.15) / 0.42, -1.0, 1.0)
    w_l = whoosh_noise * whoosh_env * np.cos((pan_curve + 1.0) * 0.25 * np.pi) * 0.72
    w_r = whoosh_noise * whoosh_env * np.sin((pan_curve + 1.0) * 0.25 * np.pi) * 0.72
    out = np.stack([w_l, w_r], axis=1).astype(np.float32)
    # Sharp shutter snap + flash capacitor ping at t = 0.42s
    snap_idx = int(0.42 * SR)
    sn = int(0.08 * SR)
    ts = np.linspace(0.0, 0.08, sn, dtype=np.float64)
    snap = _butter_highpass(rng.normal(0.0, 1.0, sn).astype(np.float32), 2800.0, order=2) * np.exp(-ts * 75.0)
    ping = np.sin(2.0 * np.pi * 2450.0 * ts) * np.exp(-ts * 32.0) * 0.45
    out[snap_idx : snap_idx + sn, 0] += (snap + ping).astype(np.float32) * 0.95
    out[snap_idx : snap_idx + sn, 1] += (snap + ping).astype(np.float32) * 0.95
    pk = float(np.max(np.abs(out))) + 1e-6
    return (out / pk * amp).astype(np.float32)


def _synth_zap_ping(amp: float = 0.34) -> np.ndarray:
    """WhatsApp-style 2-note voice-message pop ping."""
    n = int(0.36 * SR)
    out = np.zeros((n, 2), dtype=np.float32)
    for i, f in enumerate((783.99, 1046.50)):
        ln = int(0.14 * SR)
        t = np.linspace(0.0, 0.14, ln, dtype=np.float64)
        pop = np.sin(2.0 * np.pi * f * t) * np.minimum(1.0, t / 0.004) * np.exp(-t * 22.0) * amp
        _place(out, np.stack([pop, pop], axis=1).astype(np.float32), i * 0.09)
    return out


def _synth_acoustic_strum(dur_s: float = 4.5, amp: float = 0.24) -> np.ndarray:
    """Gentle nylon-guitar arpeggiated strums for wholesome grandma skit."""
    total_n = int(dur_s * SR)
    out = np.zeros((total_n, 2), dtype=np.float32)
    chords = [
        [196.0, 246.94, 293.66, 392.0],
        [220.0, 261.63, 329.63, 392.0],
        [174.61, 220.0, 261.63, 349.23],
        [146.83, 220.0, 293.66, 369.99],
    ]
    t_pos = 0.0
    c_idx = 0
    while t_pos < dur_s - 0.20:
        freqs = chords[c_idx % len(chords)]
        for s_idx, f in enumerate(freqs):
            p = t_pos + s_idx * 0.045
            idx = int(p * SR)
            if idx >= total_n - 64:
                break
            ln = min(int(1.6 * SR), total_n - idx)
            t = np.linspace(0.0, ln / SR, ln, dtype=np.float64)
            pluck = (np.sin(2.0 * np.pi * f * t) + 0.30 * np.sin(4.0 * np.pi * f * t) * np.exp(-t * 5.0)) * np.exp(-t * 2.2) * np.minimum(1.0, t / 0.006)
            out[idx : idx + ln, 0] += (pluck * 0.92 * amp).astype(np.float32)
            out[idx : idx + ln, 1] += (pluck * 1.05 * amp).astype(np.float32)
        t_pos += 1.35
        c_idx += 1
    return np.clip(out, -0.95, 0.95).astype(np.float32)


def _synth_dial_click(amp: float = 0.42) -> np.ndarray:
    """Ultra-short FM dial snap static burst (0.14s) for frantic channel zapping."""
    n = int(0.14 * SR)
    rng = np.random.default_rng(808)
    t = np.linspace(0.0, 0.14, n, dtype=np.float64)
    burst = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 900.0, 5800.0, order=2) * np.exp(-t * 18.0)
    click = np.sin(2.0 * np.pi * 620.0 * t) * np.exp(-t * 120.0) * 0.75
    st = _stereo_widen((burst * 0.8 + click * 0.6).astype(np.float32), spread_ms=3.5, width=0.5)
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


# ---------------------------------------------------------------------------
# 2. Eight Brand-New Character Personas
# ---------------------------------------------------------------------------

EXTRA_PERSONAS: dict[str, VoicePersona] = {
    **PERSONAS,
    "robo_gps": VoicePersona(
        key="robo_gps",
        voice="pt-BR-FranciscaNeural",
        rate="+6%",
        pitch="+1Hz",
        ffmpeg_af=(
            "highpass=f=240,lowpass=f=4800,equalizer=f=1800:t=q:w=1.2:g=2.4,"
            "acompressor=threshold=-16dB:ratio=3.5:attack=8:release=110:makeup=3.0,alimiter=limit=0.90"
        ),
    ),
    "reporter_heli": VoicePersona(
        key="reporter_heli",
        voice="pt-BR-AntonioNeural",
        rate="+18%",
        pitch="+3Hz",
        ffmpeg_af=(
            "highpass=f=450,lowpass=f=2800,acrusher=bits=9:mode=log:aa=1,"
            "equalizer=f=1500:t=q:w=1.2:g=4.0,"
            "acompressor=threshold=-14dB:ratio=5.0:attack=5:release=90:makeup=4.2,alimiter=limit=0.90"
        ),
    ),
    "vendedor_tv": VoicePersona(
        key="vendedor_tv",
        voice="pt-BR-AntonioNeural",
        rate="+20%",
        pitch="+5Hz",
        ffmpeg_af=(
            "highpass=f=120,equalizer=f=2200:t=q:w=1.2:g=3.6,equalizer=f=7800:t=h:w=0.9:g=2.8,"
            "acompressor=threshold=-14dB:ratio=4.8:attack=5:release=95:makeup=4.4,alimiter=limit=0.92"
        ),
    ),
    "disclaimer_turbo": VoicePersona(
        key="disclaimer_turbo",
        voice="pt-BR-AntonioNeural",
        rate="+38%",
        pitch="+2Hz",
        ffmpeg_af=(
            "highpass=f=220,lowpass=f=4400,atempo=1.22,"
            "acompressor=threshold=-15dB:ratio=4.5:attack=4:release=80:makeup=4.0,alimiter=limit=0.90"
        ),
    ),
    "astrologa": VoicePersona(
        key="astrologa",
        voice="pt-BR-FranciscaNeural",
        rate="-12%",
        pitch="-3Hz",
        ffmpeg_af=(
            "highpass=f=90,equalizer=f=210:t=q:w=1.0:g=2.5,equalizer=f=4200:t=h:w=0.9:g=1.6,"
            "acompressor=threshold=-18dB:ratio=3.0:attack=14:release=160:makeup=2.8,alimiter=limit=0.90"
        ),
    ),
    "vozinha": VoicePersona(
        key="vozinha",
        voice="pt-BR-FranciscaNeural",
        rate="-10%",
        pitch="+4Hz",
        ffmpeg_af=(
            "highpass=f=360,lowpass=f=2900,equalizer=f=1450:t=q:w=1.3:g=3.4,"
            "acompressor=threshold=-15dB:ratio=4.2:attack=8:release=110:makeup=3.6,alimiter=limit=0.90"
        ),
    ),
    "narrador_futebol": VoicePersona(
        key="narrador_futebol",
        voice="pt-BR-AntonioNeural",
        rate="+26%",
        pitch="+7Hz",
        ffmpeg_af=(
            "highpass=f=140,equalizer=f=1900:t=q:w=1.2:g=4.2,equalizer=f=7200:t=h:w=0.9:g=2.5,"
            "acompressor=threshold=-14dB:ratio=5.0:attack=5:release=90:makeup=4.5,alimiter=limit=0.92"
        ),
    ),
    "novela_drama": VoicePersona(
        key="novela_drama",
        voice="pt-BR-ThalitaMultilingualNeural",
        rate="-6%",
        pitch="+1Hz",
        ffmpeg_af=(
            "highpass=f=95,equalizer=f=200:t=q:w=1.1:g=2.2,equalizer=f=5200:t=h:w=0.9:g=2.0,"
            "acompressor=threshold=-17dB:ratio=3.2:attack=12:release=140:makeup=3.0,alimiter=limit=0.90"
        ),
    ),
}


def _synth_extra_persona_clip(
    ffmpeg_exe: str,
    text: str,
    persona_key: str,
    tmp_dir: Path,
    tag: str,
) -> np.ndarray:
    persona = EXTRA_PERSONAS[persona_key]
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
        f"silenceremove=start_periods=1:start_duration=0.02:start_threshold=-45dB,{persona.ffmpeg_af}",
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
# 3. Eight Brand-New Creative Radio Formats
# ---------------------------------------------------------------------------


@dataclasses.dataclass(frozen=True)
class FormatCue:
    text: str
    persona: str
    gap_after_prev_s: float
    stutter: bool = False
    tape_stop_end: bool = False
    pan: float = 0.0
    hook_fx: bool = False


@dataclasses.dataclass(frozen=True)
class FormatSpotSpec:
    preview_filename: str
    live_station: str
    live_filename: str
    title: str
    artist: str
    bed_kind: str
    reverb_wet: float
    duck_floor: float
    cues: list[FormatCue]


def _build_format_bed(
    kind: str,
    total_s: float,
    cue_spans: list[tuple[float, float]],
    ffmpeg_exe: str,
) -> tuple[np.ndarray, np.ndarray]:
    total_n = int(total_s * SR)
    bed = np.zeros((total_n, 2), dtype=np.float32)
    laughs = np.zeros((total_n, 2), dtype=np.float32)

    def _song(rel: str, start_s: float, dur_s: float, amp: float = 0.44) -> np.ndarray | None:
        return _load_audio_clip(ffmpeg_exe, STATIONS_ROOT / rel, start_s=start_s, dur_s=dur_s, amp=amp, fade_in=0.03, fade_out=0.14)

    def _place_laugh(fname: str, at_s: float, amp: float = 0.64, pan: float = 0.0) -> None:
        lg = _load_laugh(ffmpeg_exe, fname, amp=amp, pan=pan)
        if lg is not None:
            _place(laughs, lg, max(0.0, at_s))

    if kind == "gps_surtado":
        _place(bed, _synth_gps_chime(amp=0.36), 0.02)
        _place(bed, _synth_blinker(clicks=4, interval_s=0.38, amp=0.30), 0.20)
        _place(bed, _synth_gps_chime(amp=0.34), max(0.0, cue_spans[1][0] - 0.14))
        _place(bed, _synth_tire_screech(0.60, amp=0.38), max(0.0, cue_spans[2][0] - 0.25))
        _place(bed, _synth_record_scratch(0.36, amp=0.52), max(0.0, cue_spans[2][1] - 0.04))
        _place_laugh("ele_gargalhada.wav", cue_spans[2][1] + 0.04, amp=0.64, pan=0.32)
        t_music = cue_spans[3][0] - 0.08
        _place(bed, _synth_sub_drop(1.05, 96.0, 36.0, amp=0.50), max(0.0, t_music))
        bed += _synth_drum_groove(total_s, max(0.0, t_music), bpm=122.0, style="fm_rock", amp=0.27)
        bed += _synth_chord_progression(total_s, max(0.0, t_music), [[220.0, 261.63, 329.63], [196.0, 246.94, 293.66]], chord_dur_s=1.9, amp=0.26)

    elif kind == "helicoptero_policia":
        # Helicopter blades thumping under whole breaking report!
        bed += _synth_helicopter_rotor(total_s, amp=0.24)
        _place(bed, _synth_siren_whoop(0.65, amp=0.28), 0.15)
        _place(bed, _synth_walkie_beep(amp=0.36), max(0.0, cue_spans[0][0] - 0.18))
        _place(bed, _synth_walkie_beep(amp=0.34), max(0.0, cue_spans[0][1] - 0.02))
        _place(bed, _synth_tire_screech(0.55, amp=0.34), max(0.0, cue_spans[1][0] + 0.15))
        _place_laugh("ela_risada.wav", cue_spans[1][1] + 0.04, amp=0.62, pan=-0.30)
        _place(bed, _synth_siren_whoop(0.55, amp=0.26), max(0.0, cue_spans[2][0] - 0.20))
        _place(bed, _synth_airhorn((0.12, 0.28), gap_s=0.06, amp=0.36), max(0.0, cue_spans[2][0] - 0.10))
        bed += _synth_drum_groove(total_s, max(0.0, cue_spans[2][0]), bpm=130.0, style="baile", amp=0.28)

    elif kind == "tiao_turbo":
        # Used-car / sketchy mechanic infomercial + 2x legal disclaimer + sub drop!
        _place(bed, _synth_engine_rev(1.05, amp=0.38), 0.0)
        _place(bed, _synth_chime(cue_spans[0][0], total_n, [523.25, 659.25, 783.99, 1046.50], amp=0.22), 0.0)
        bed += _synth_chord_progression(total_s, cue_spans[0][0], [[196.0, 246.94, 293.66], [220.0, 277.18, 329.63]], chord_dur_s=1.8, amp=0.24)
        _place(bed, _synth_laser_zap(0.28, amp=0.34), max(0.0, cue_spans[1][0] - 0.10))
        _place(bed, _synth_record_scratch(0.32, amp=0.48), max(0.0, cue_spans[2][0] - 0.08))
        _place(bed, _synth_sub_drop(1.25, 90.0, 31.0, amp=0.60), max(0.0, cue_spans[3][0] - 0.05))
        bed += _synth_drum_groove(total_s, max(0.0, cue_spans[3][0]), bpm=140.0, style="80s", amp=0.28)

    elif kind == "horoscopo_sincerao":
        # Mystical harp -> velvet astrology -> blunt burn + glass break/scratch + club drop!
        _place(bed, _synth_harp_sweep(1.50, amp=0.30), 0.0)
        t_cut = cue_spans[1][1] - 0.04
        _place(bed, _synth_chord_progression(max(1.2, t_cut), 0.1, [[146.83, 220.0, 261.63, 349.23]], chord_dur_s=3.0, amp=0.26, epiano=True), 0.0)
        _place(bed, _synth_record_scratch(0.38, amp=0.56), max(0.0, cue_spans[1][1] - 0.02))
        _place_laugh("ela_gargalhada.wav", cue_spans[2][1] + 0.04, amp=0.65, pan=0.28)
        _place_laugh("ele_risadinha.wav", cue_spans[2][1] + 0.28, amp=0.60, pan=-0.28)
        t_club = cue_spans[3][0] - 0.10
        _place(bed, _synth_sub_drop(1.10, 94.0, 35.0, amp=0.55), max(0.0, t_club))
        bed += _synth_drum_groove(total_s, max(0.0, t_club), bpm=124.0, style="club", amp=0.29)

    elif kind == "radar_multa":
        # High-speed car whoosh + radar camera SNAP! -> soccer-goal hype announcer + EDM banger!
        _place(bed, _synth_camera_flash(amp=0.46), 0.05)
        _place(bed, _synth_siren_whoop(0.42, amp=0.26), 0.55)
        _place(bed, _synth_sub_drop(1.05, 106.0, 36.0, amp=0.54), max(0.0, cue_spans[1][0] - 0.04))
        bed += _synth_drum_groove(total_s, max(0.0, cue_spans[1][0]), bpm=136.0, style="club", amp=0.29)
        _place_laugh("ele_gargalhada.wav", cue_spans[1][1] + 0.03, amp=0.62, pan=-0.30)
        _place(bed, _synth_airhorn((0.14,), amp=0.36), max(0.0, cue_spans[2][0] - 0.08))

    elif kind == "audio_da_vo":
        # Zap notification pop -> cozy nylon guitar strums under grandma WhatsApp audio -> laughs!
        _place(bed, _synth_zap_ping(amp=0.38), 0.05)
        _place(bed, _synth_acoustic_strum(max(3.0, cue_spans[1][1] + 0.6), amp=0.25), 0.35)
        _place(bed, _synth_zap_ping(amp=0.34), max(0.0, cue_spans[1][1] + 0.02))
        _place_laugh("ela_gargalhada.wav", cue_spans[1][1] + 0.12, amp=0.64, pan=-0.28)
        _place_laugh("ele_risadinha.wav", cue_spans[1][1] + 0.36, amp=0.60, pan=0.30)
        t_out = cue_spans[2][0] - 0.08
        _place(bed, _synth_chime(max(0.0, t_out), total_n, [523.25, 659.25, 783.99, 987.77], amp=0.20), 0.0)
        bed += _synth_chord_progression(total_s, max(0.0, t_out), [[196.0, 246.94, 293.66, 369.99]], chord_dur_s=2.4, amp=0.27, epiano=True)

    elif kind == "zapping_maluco":
        # Hyper channel-surfing across 4 REAL songs from 4 different genres in rapid bursts!
        snips = [
            (r"02_Rewind_80_90\Abba - dancing queen.mp3", 36.0, 1.35),
            (r"06_Baile_da_Rua\Claudinho & Buchecha - Fico Assim Sem Você.mp3", 28.0, 1.25),
            (r"10_Forro_e_Sertanejo\Chicabana - Camaro Amarelo.mp3", 38.0, 1.25),
            (r"02_Rewind_80_90\AC-DC - Highway to Hell.mp3", 48.0, 4.20),
        ]
        _place(bed, _synth_radio_tuning(0.55, amp=0.30), 0.0)
        cur = cue_spans[0][0] - 0.05
        for rel, st_s, d_s in snips:
            _place(bed, _synth_dial_click(amp=0.40), max(0.0, cur - 0.08))
            clip_s = _song(rel, start_s=st_s, dur_s=d_s, amp=0.46)
            if clip_s is not None:
                _place(bed, clip_s, max(0.0, cur))
            cur += d_s + 0.12
        _place(bed, _synth_record_scratch(0.36, amp=0.52), max(0.0, cue_spans[1][0] - 0.06))
        _place_laugh("ele_gargalhada.wav", cue_spans[1][1] + 0.04, amp=0.64, pan=0.28)
        bed += _synth_drum_groove(total_s, max(0.0, cue_spans[-1][0] - 0.1), bpm=116.0, style="80s", amp=0.24)

    elif kind == "terapia_casal":
        # Stereo car-argument sitcom -> sudden airhorn referee -> Chicabana / road groove!
        _place(
            bed,
            _synth_chord_progression(cue_spans[2][1], 0.0, [[196.0, 246.94, 293.66], [174.61, 220.0, 261.63]], chord_dur_s=2.0, amp=0.20, epiano=True),
            0.0,
        )
        _place(bed, _synth_record_scratch(0.35, amp=0.50), max(0.0, cue_spans[2][1] - 0.04))
        _place(bed, _synth_airhorn((0.14, 0.25), gap_s=0.05, amp=0.38), max(0.0, cue_spans[3][0] - 0.28))
        _place_laugh("ela_risada.wav", cue_spans[2][1] + 0.04, amp=0.64, pan=0.32)
        t_go = cue_spans[3][0] - 0.05
        bed += _synth_drum_groove(total_s, max(0.0, t_go), bpm=128.0, style="fm_rock", amp=0.27)
        bed += _synth_chord_progression(total_s, max(0.0, t_go), [[146.83, 220.0, 293.66], [196.0, 246.94, 293.66]], chord_dur_s=1.8, amp=0.26)

    return np.clip(bed, -0.95, 0.95).astype(np.float32), np.clip(laughs, -0.95, 0.95).astype(np.float32)


FORMAT_SPOTS: list[FormatSpotSpec] = [
    FormatSpotSpec(
        preview_filename="01_CDR_2000__GPS_Surtado.mp3",
        live_station="01_CDR_2000",
        live_filename="dirigindo_gps_surtado.mp3",
        title="GPS Surtado - CDR 2000",
        artist="ViceWaves Radio Show",
        bed_kind="gps_surtado",
        reverb_wet=0.18,
        duck_floor=0.40,
        cues=[
            FormatCue("Em trezentos metros... vire à direita.", "robo_gps", 0.35),
            FormatCue("Eu disse direita! Você virou na contramão de novo, abençoado?!", "robo_gps", 0.55),
            FormatCue("Quer saber?! Desisto, dirige no ouvido mesmo e aumenta esse som!", "deboche_f", 0.22, tape_stop_end=True, pan=0.28),
            FormatCue("Navegando no estilo! CD-R Dois Mil!", "hype_dj", 0.95, hook_fx=True),
        ],
    ),
    FormatSpotSpec(
        preview_filename="02_Baile_da_Rua__Helicoptero_Perseguicao.mp3",
        live_station="06_Baile_da_Rua",
        live_filename="policia_helicoptero_aovivo.mp3",
        title="Helicoptero ao Vivo - Baile da Rua",
        artist="ViceWaves Radio Show",
        bed_kind="helicoptero_policia",
        reverb_wet=0.19,
        duck_floor=0.44,
        cues=[
            FormatCue("Atenção estúdio! Aqui é do helicóptero de Vice City! O suspeito acabou de entrar numa fuga cinematográfica!", "reporter_heli", 0.35, pan=-0.20),
            FormatCue("E o cara ainda tá dando seta antes de furar o sinal vermelho, meu Deus do céu!", "deboche_f", 0.16, pan=0.35),
            FormatCue("SE É PRA FUGIR DA POLÍCIA, FOGE COM GRAVE NO TALO! Baile da Rua!", "hype_dj", 0.95, stutter=True, hook_fx=True),
        ],
    ),
    FormatSpotSpec(
        preview_filename="03_SubZero_140__Comercial_Tiao_Turbo.mp3",
        live_station="03_SubZero_140",
        live_filename="geral_comercial_tiao_turbo.mp3",
        title="Oficina do Tiao Turbo - SubZero 140",
        artist="ViceWaves Radio Show",
        bed_kind="tiao_turbo",
        reverb_wet=0.18,
        duck_floor=0.38,
        cues=[
            FormatCue("O carro tá batendo pino? O escapamento caiu na esquina? Vem pra Oficina do Tião Turbo!", "vendedor_tv", 0.65),
            FormatCue("Traz o carro andando... que a gente garante que ele sai de guincho!", "vendedor_tv", 0.12, pan=-0.22),
            FormatCue("A Oficina do Tião não se responsabiliza por peças faltando, para-choque amarrado com arame ou perda total durante a garantia.", "disclaimer_turbo", 0.15, pan=0.30),
            FormatCue("Oferecimento: SubZero Cento e Quarenta! Só grave que desmonta lataria!", "hype_dj", 0.25, hook_fx=True),
        ],
    ),
    FormatSpotSpec(
        preview_filename="04_Afterhours__Horoscopo_Sincerao.mp3",
        live_station="04_Afterhours",
        live_filename="noite_horoscopo_sincerao.mp3",
        title="Horoscopo Sincerao - Afterhours",
        artist="ViceWaves Radio Show",
        bed_kind="horoscopo_sincerao",
        reverb_wet=0.26,
        duck_floor=0.40,
        cues=[
            FormatCue("Os astros da madrugada revelam uma energia mágica para você esta noite...", "astrologa", 0.55),
            FormatCue("Áries, Touro e Gêmeos: o universo mandou avisar que você vai gastar dinheiro que não tem e mandar mensagem pro ex às quatro da manhã.", "astrologa", 0.18, tape_stop_end=True),
            FormatCue("Olha o conselho astral! Melhor nem pegar no celular, só acelera!", "deboche_f", 0.25, pan=0.30),
            FormatCue("Seu destino hoje é a pista! Afterhours!", "hype_dj", 0.95, hook_fx=True),
        ],
    ),
    FormatSpotSpec(
        preview_filename="05_Modo_Foco__Radar_Foto_Multa.mp3",
        live_station="07_Modo_Foco",
        live_filename="velocidade_radar_foto.mp3",
        title="Foto no Radar - Modo Foco",
        artist="ViceWaves Radio Show",
        bed_kind="radar_multa",
        reverb_wet=0.20,
        duck_floor=0.42,
        cues=[
            FormatCue("OLHA O FLASH! PASSOU NO RADAR A DUZENTOS POR HORA E AINDA FEZ POSSE PRA FOTO TRÊS POR QUATRO!", "narrador_futebol", 0.62),
            FormatCue("Parabéns, piloto! Acabou de ganhar o quadro de funcionário do mês no Detran de Vice City!", "deboche_f", 0.16, pan=0.32),
            FormatCue("MÁXIMA ROTAÇÃO! MODO FOCO!", "hype_dj", 0.90, stutter=True, hook_fx=True),
        ],
    ),
    FormatSpotSpec(
        preview_filename="06_Brasilidades_FM__Audio_da_Vo.mp3",
        live_station="05_Brasilidades_FM",
        live_filename="geral_audio_da_vo.mp3",
        title="Audio da Vo - Brasilidades FM",
        artist="ViceWaves Radio Show",
        bed_kind="audio_da_vo",
        reverb_wet=0.18,
        duck_floor=0.42,
        cues=[
            FormatCue("Oi meu neto, a vó tá mandando esse áudio de três minutos só pra perguntar...", "vozinha", 0.36, pan=-0.22),
            FormatCue("Como é que aumenta a letra desse celular e por que você tá dirigindo rápido desse jeito?!", "vozinha", 0.16, pan=-0.22),
            FormatCue("Manda um beijo pra vó e põe um som de respeito no carro! Brasilidades FM!", "hype_dj", 1.15, hook_fx=True),
        ],
    ),
    FormatSpotSpec(
        preview_filename="07_Rewind_80_90__Zapping_Maluco.mp3",
        live_station="02_Rewind_80_90",
        live_filename="geral_zapping_maluco.mp3",
        title="Zapping Maluco - Rewind 80/90",
        artist="ViceWaves Radio Show",
        bed_kind="zapping_maluco",
        reverb_wet=0.20,
        duck_floor=0.45,
        cues=[
            FormatCue("Tira o dedo desse botão! Para de trocar de rádio toda hora!", "maluco_mega", 0.55, pan=-0.28),
            FormatCue("Se decide! Disco, pagode, modão ou rock... aqui tem de tudo, só falta você sossegar!", "deboche_f", 2.90, pan=0.28),
            FormatCue("Fica quieto aí que essa estação é braba! Rewind Oitenta e Noventa!", "hype_dj", 1.00, hook_fx=True),
        ],
    ),
    FormatSpotSpec(
        preview_filename="08_Forro_e_Sertanejo__Terapia_do_Casal.mp3",
        live_station="10_Forro_e_Sertanejo",
        live_filename="geral_terapia_do_casal.mp3",
        title="Terapia do Casal no Carro - Forro e Sertanejo",
        artist="ViceWaves Radio Show",
        bed_kind="terapia_casal",
        reverb_wet=0.21,
        duck_floor=0.40,
        cues=[
            FormatCue("Amor, eu já te falei cem vezes que era pra entrar naquela rua!", "novela_drama", 0.25, pan=-0.55),
            FormatCue("Você quer dirigir você?! Pega o volante então!", "ouvinte_tel", 0.08, pan=0.55),
            FormatCue("Eu não disse nada, você que tá nervoso sem motivo!", "novela_drama", 0.08, tape_stop_end=True, pan=-0.55),
            FormatCue("EI CASAL, CHEGA DE DR! Põe um modão alto que resolve na hora! Forró e Sertanejo!", "hype_dj", 0.95, hook_fx=True),
        ],
    ),
]


def render_format_spot(ffmpeg_exe: str, spec: FormatSpotSpec, out_dir: Path) -> Path:
    out_dir.mkdir(parents=True, exist_ok=True)
    dest = out_dir / spec.preview_filename
    with tempfile.TemporaryDirectory(prefix="vw_fmt_") as td:
        tdir = Path(td)
        clips: list[np.ndarray] = []
        for idx, cue in enumerate(spec.cues):
            clip = _synth_extra_persona_clip(ffmpeg_exe, cue.text, cue.persona, tdir, f"cue{idx}")
            if cue.stutter:
                clip = _apply_stutter_chop(clip, chop_ms=112.0, repeats=3)
            if cue.tape_stop_end:
                clip = _apply_tape_stop_voice(clip, tail_s=0.35)
            if abs(cue.pan) > 0.01:
                clip = _pan_stereo(clip, cue.pan)
            if cue.hook_fx:
                clip = _apply_hook_doubler(clip, tail_s=1.35, mix=0.30)
                clip, _ = _apply_tail_pingpong_echo(clip, delay_ms=232.0, echo_mix=0.90)
            clips.append(clip)

        cursor_s = 0.0
        cue_spans: list[tuple[float, float]] = []
        for cue, clip in zip(spec.cues, clips):
            start_s = max(0.0, cursor_s + cue.gap_after_prev_s)
            end_s = start_s + len(clip) / SR
            cue_spans.append((start_s, end_s))
            cursor_s = end_s

        total_s = cursor_s + 1.50
        total_n = int(total_s * SR)

        bed, laughs = _build_format_bed(spec.bed_kind, total_s, cue_spans, ffmpeg_exe)
        bed = bed[:total_n]
        laughs = laughs[:total_n]

        voice_dry = laughs.copy()
        for clip, (start_s, _) in zip(clips, cue_spans):
            _place(voice_dry, clip, start_s)

        voice_wet = _stereo_plate_reverb(voice_dry, wet=spec.reverb_wet, predelay_ms=20.0)[:total_n]
        duck = _sidechain_duck_envelope(voice_wet, duck_floor=spec.duck_floor)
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
    parser = argparse.ArgumentParser(description="ViceWaves — 8 Formatos Criativos Inéditos")
    parser.add_argument("--out-dir", type=Path, default=DEFAULT_FORMAT_DIR)
    parser.add_argument("--install", action="store_true", help="Copia para as pastas vinhetas/ vivas")
    args = parser.parse_args()

    ffmpeg_exe, _ = find_ffmpeg_pair()
    for idx, spec in enumerate(FORMAT_SPOTS, start=1):
        print(f"[{idx}/{len(FORMAT_SPOTS)}] Criando formato: {spec.preview_filename}...", flush=True)
        preview = render_format_spot(ffmpeg_exe, spec, args.out_dir)
        print(f"  [OK] {preview}")
        if args.install:
            live_dir = STATIONS_ROOT / spec.live_station / "vinhetas"
            live_dir.mkdir(parents=True, exist_ok=True)
            dst = live_dir / spec.live_filename
            shutil.copy2(preview, dst)
            print(f"  [LIVE] {dst}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
