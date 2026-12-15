"""ViceWaves Vinheta Studio — Broadcast FM mastering, SFX & Jovem Pan-style jingles.

Works both with real microphone recordings (e.g. Fifine USB Mic) and natural PT-BR
neural voices for fast prototyping. Requires ffmpeg + numpy + scipy (+ edge-tts for --demo).

Examples:
    python tools/vinheta_studio.py --list-presets
    python tools/vinheta_studio.py --demo --out-dir "C:\\...\\scripts\\vicewaves_stations\\.preview_vinhetas"
    python tools/vinheta_studio.py --master "minha_voz.wav" --preset cdr2000 --out "vinheta_final.mp3"
"""

from __future__ import annotations

import argparse
import asyncio
import dataclasses
import glob
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Callable

import numpy as np
from scipy import signal
from scipy.io import wavfile

SR = 48_000


@dataclasses.dataclass(frozen=True)
class StationPreset:
    key: str
    label: str
    intro_lead_s: float
    tail_pad_s: float
    duck_floor: float
    echo_mix: float
    echo_delay_ms: float
    reverb_mix: float
    bed_builder: str


STATION_PRESETS: dict[str, StationPreset] = {
    "cdr2000": StationPreset(
        key="cdr2000",
        label="CD-R 2000 (Jovem Pan FM 2000s)",
        intro_lead_s=0.75,
        tail_pad_s=1.75,
        duck_floor=0.38,
        echo_mix=0.92,
        echo_delay_ms=238.0,
        reverb_mix=0.22,
        bed_builder="cdr2000",
    ),
    "rewind": StationPreset(
        key="rewind",
        label="Rewind 80/90 (Fita K7 & Flashback)",
        intro_lead_s=0.88,
        tail_pad_s=1.65,
        duck_floor=0.40,
        echo_mix=0.62,
        echo_delay_ms=260.0,
        reverb_mix=0.26,
        bed_builder="rewind",
    ),
    "subzero": StationPreset(
        key="subzero",
        label="SubZero 140 (Dubstep & Sub Pesado)",
        intro_lead_s=0.70,
        tail_pad_s=1.65,
        duck_floor=0.34,
        echo_mix=0.95,
        echo_delay_ms=225.0,
        reverb_mix=0.24,
        bed_builder="subzero",
    ),
    "afterhours": StationPreset(
        key="afterhours",
        label="Afterhours (Jovem Pan Na Balada)",
        intro_lead_s=0.80,
        tail_pad_s=1.85,
        duck_floor=0.40,
        echo_mix=0.94,
        echo_delay_ms=242.0,
        reverb_mix=0.28,
        bed_builder="afterhours",
    ),
    "brasilidades": StationPreset(
        key="brasilidades",
        label="Brasilidades FM (Solar & MPB)",
        intro_lead_s=0.65,
        tail_pad_s=1.40,
        duck_floor=0.42,
        echo_mix=0.48,
        echo_delay_ms=240.0,
        reverb_mix=0.20,
        bed_builder="brasilidades",
    ),
    "baile": StationPreset(
        key="baile",
        label="Baile da Rua (Paredão & DJ)",
        intro_lead_s=0.65,
        tail_pad_s=1.60,
        duck_floor=0.36,
        echo_mix=1.00,
        echo_delay_ms=195.0,
        reverb_mix=0.20,
        bed_builder="baile",
    ),
    "modofoco": StationPreset(
        key="modofoco",
        label="Modo Foco (Curta & Explosiva)",
        intro_lead_s=0.40,
        tail_pad_s=1.05,
        duck_floor=0.34,
        echo_mix=0.58,
        echo_delay_ms=185.0,
        reverb_mix=0.14,
        bed_builder="modofoco",
    ),
    "podcast_abertura": StationPreset(
        key="podcast_abertura",
        label="Estúdio Talk (Abertura Podcast Cinematográfica)",
        intro_lead_s=1.05,
        tail_pad_s=1.75,
        duck_floor=0.42,
        echo_mix=0.30,
        echo_delay_ms=270.0,
        reverb_mix=0.22,
        bed_builder="podcast_abertura",
    ),
    "podcast_encerramento": StationPreset(
        key="podcast_encerramento",
        label="Estúdio Talk (Transição / Encerramento)",
        intro_lead_s=0.55,
        tail_pad_s=1.45,
        duck_floor=0.42,
        echo_mix=0.28,
        echo_delay_ms=280.0,
        reverb_mix=0.22,
        bed_builder="podcast_encerramento",
    ),
    "balada": StationPreset(
        key="balada",
        label="Balada & Club (Pista VIP 3D)",
        intro_lead_s=0.75,
        tail_pad_s=1.75,
        duck_floor=0.40,
        echo_mix=0.90,
        echo_delay_ms=230.0,
        reverb_mix=0.28,
        bed_builder="afterhours",
    ),
    "forro": StationPreset(
        key="forro",
        label="Forró & Sertanejo (Estrada & Festa)",
        intro_lead_s=0.65,
        tail_pad_s=1.45,
        duck_floor=0.38,
        echo_mix=0.78,
        echo_delay_ms=225.0,
        reverb_mix=0.20,
        bed_builder="forro",
    ),
    "chuva": StationPreset(
        key="chuva",
        label="Chuva & Madrugada (Lo-Fi Íntimo)",
        intro_lead_s=0.95,
        tail_pad_s=1.85,
        duck_floor=0.46,
        echo_mix=0.16,
        echo_delay_ms=275.0,
        reverb_mix=0.25,
        bed_builder="chuva",
    ),
}


def find_ffmpeg_pair() -> tuple[str, str]:
    """Locate ffmpeg and ffprobe either on PATH or in WinGet's package directory."""
    ff = shutil.which("ffmpeg")
    fp = shutil.which("ffprobe")
    if ff and fp:
        return ff, fp

    local_app = os.environ.get("LOCALAPPDATA", "")
    search_roots = []
    if local_app:
        search_roots.append(Path(local_app) / "Microsoft" / "WinGet" / "Packages")
    search_roots.extend([Path(r"C:\ffmpeg\bin"), Path(r"C:\Program Files\ffmpeg\bin")])

    for root in search_roots:
        if not root.exists():
            continue
        for pat in ("**/ffmpeg.exe", "ffmpeg.exe"):
            hits = list(root.glob(pat))
            if hits:
                cand_ff = hits[0]
                cand_fp = cand_ff.with_name("ffprobe.exe")
                return str(cand_ff), (str(cand_fp) if cand_fp.exists() else (fp or ""))

    raise FileNotFoundError(
        "ffmpeg.exe nao encontrado. Instale com: winget install Gyan.FFmpeg.Essentials"
    )


def _butter_lowpass(sig: np.ndarray, cutoff_hz: float, order: int = 4) -> np.ndarray:
    nyq = 0.5 * SR
    wn = min(0.96, max(0.001, cutoff_hz / nyq))
    sos = signal.butter(order, wn, btype="low", output="sos")
    return signal.sosfilt(sos, sig, axis=0).astype(np.float32)


def _butter_highpass(sig: np.ndarray, cutoff_hz: float, order: int = 3) -> np.ndarray:
    nyq = 0.5 * SR
    wn = min(0.96, max(0.0005, cutoff_hz / nyq))
    sos = signal.butter(order, wn, btype="high", output="sos")
    return signal.sosfilt(sos, sig, axis=0).astype(np.float32)


def _butter_bandpass(sig: np.ndarray, lo_hz: float, hi_hz: float, order: int = 3) -> np.ndarray:
    nyq = 0.5 * SR
    lo = min(0.92, max(0.001, lo_hz / nyq))
    hi = min(0.96, max(lo + 0.01, hi_hz / nyq))
    sos = signal.butter(order, [lo, hi], btype="band", output="sos")
    return signal.sosfilt(sos, sig, axis=0).astype(np.float32)


def _stereo_widen(mono: np.ndarray, spread_ms: float = 9.0, width: float = 0.45) -> np.ndarray:
    n = len(mono)
    d = max(1, int(spread_ms * 0.001 * SR))
    right = np.zeros(n, dtype=np.float32)
    if d < n:
        right[d:] = mono[:-d] * (1.0 - width * 0.15)
    left = mono.astype(np.float32)
    mid = 0.5 * (left + right)
    side = 0.5 * (left - right) * width
    return np.stack([mid + side, mid - side], axis=1).astype(np.float32)


def _env_fade(n: int, attack_s: float = 0.02, release_s: float = 0.08) -> np.ndarray:
    env = np.ones(n, dtype=np.float32)
    a = min(n // 2, int(attack_s * SR))
    r = min(n // 2, int(release_s * SR))
    if a > 0:
        env[:a] = np.sin(np.linspace(0.0, 0.5 * np.pi, a, dtype=np.float32))
    if r > 0:
        env[-r:] = np.cos(np.linspace(0.0, 0.5 * np.pi, r, dtype=np.float32))
    return env


def _synth_riser(dur_s: float, f0: float = 280.0, f1: float = 6500.0, amp: float = 0.30, rng_seed: int = 7) -> np.ndarray:
    n = int(dur_s * SR)
    rng = np.random.default_rng(rng_seed)
    noise = rng.normal(0.0, 1.0, (n, 2)).astype(np.float32)
    # 3 overlapping resonant bands stepping upward smoothly
    out = np.zeros((n, 2), dtype=np.float32)
    t = np.linspace(0.0, 1.0, n, dtype=np.float32)
    bands = 6
    for i in range(bands):
        center_t = (i + 0.5) / bands
        fc = f0 * ((f1 / f0) ** center_t)
        bp = _butter_bandpass(noise, fc * 0.65, min(14000.0, fc * 1.45), order=2)
        w = np.exp(-((t - center_t) ** 2) / (2.0 * (0.20 ** 2))).astype(np.float32)
        out += bp * w[:, None]
    swell = (t ** 1.9) * np.cos(np.clip((t - 0.92) / 0.08, 0.0, 1.0) * 0.5 * np.pi)
    out *= swell[:, None]
    peak = np.max(np.abs(out)) + 1e-6
    return (out / peak * amp).astype(np.float32)


def _synth_sub_drop(dur_s: float = 1.15, f_start: float = 95.0, f_end: float = 34.0, amp: float = 0.52) -> np.ndarray:
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    freq = f_end + (f_start - f_end) * np.exp(-t * 6.5)
    phase = 2.0 * np.pi * np.cumsum(freq) / SR
    sub = np.sin(phase) + 0.18 * np.sin(phase * 2.0)
    decay = np.exp(-t * 3.1)
    att = np.minimum(1.0, t / 0.008)
    mono = np.tanh(sub * 1.1) * decay * att * amp
    return np.stack([mono, mono], axis=1).astype(np.float32)


def _synth_pad_chord(
    dur_s: float,
    freqs_hz: list[float],
    amp: float = 0.24,
    lpf_hz: float = 2400.0,
    attack_s: float = 0.25,
    release_s: float = 0.90,
) -> np.ndarray:
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    left = np.zeros(n, dtype=np.float64)
    right = np.zeros(n, dtype=np.float64)
    for idx, f in enumerate(freqs_hz):
        # Warm analog saw+sine blend with subtle stereo detune
        f_l = f * (1.0 - 0.0028 * (1 + (idx % 2)))
        f_r = f * (1.0 + 0.0028 * (1 + (idx % 2)))
        s_l = np.sin(2.0 * np.pi * f_l * t) + 0.35 * np.sin(4.0 * np.pi * f_l * t) + 0.14 * np.sin(6.0 * np.pi * f_l * t)
        s_r = np.sin(2.0 * np.pi * f_r * t) + 0.35 * np.sin(4.0 * np.pi * f_r * t) + 0.14 * np.sin(6.0 * np.pi * f_r * t)
        left += s_l
        right += s_r
    st = np.stack([left, right], axis=1).astype(np.float32) / max(1.0, len(freqs_hz) * 1.1)
    st = _butter_lowpass(st, lpf_hz, order=3)
    st *= _env_fade(n, attack_s=attack_s, release_s=release_s)[:, None]
    peak = np.max(np.abs(st)) + 1e-6
    return (st / peak * amp).astype(np.float32)


def _synth_chime(t_offset_s: float, total_n: int, freqs_hz: list[float], amp: float = 0.20) -> np.ndarray:
    out = np.zeros((total_n, 2), dtype=np.float32)
    start = int(t_offset_s * SR)
    for i, f in enumerate(freqs_hz):
        s_idx = start + int(i * 0.065 * SR)
        if s_idx >= total_n:
            break
        len_s = min(int(1.4 * SR), total_n - s_idx)
        t = np.linspace(0.0, len_s / SR, len_s, dtype=np.float64)
        tone = (np.sin(2.0 * np.pi * f * t) + 0.22 * np.sin(4.0 * np.pi * f * t)) * np.exp(-t * 3.4)
        tone *= np.minimum(1.0, t / 0.006)
        pan = -0.35 + 0.70 * (i / max(1, len(freqs_hz) - 1))
        g_l = np.cos((pan + 1.0) * 0.25 * np.pi)
        g_r = np.sin((pan + 1.0) * 0.25 * np.pi)
        out[s_idx : s_idx + len_s, 0] += (tone * g_l * amp).astype(np.float32)
        out[s_idx : s_idx + len_s, 1] += (tone * g_r * amp).astype(np.float32)
    return out


def _synth_tape_rewind(dur_s: float = 0.62, amp: float = 0.36) -> np.ndarray:
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    # Cassette motor whir + high-speed tape chirp sweep
    whir_freq = 420.0 + 1850.0 * np.sin(np.pi * (t / dur_s))
    chirp = np.sin(2.0 * np.pi * np.cumsum(whir_freq) / SR)
    mod = 0.55 + 0.45 * np.sin(2.0 * np.pi * 24.0 * t)
    rng = np.random.default_rng(80)
    hiss = _butter_bandpass(rng.normal(0.0, 0.35, n).astype(np.float32), 1400.0, 6200.0)
    mono = (chirp * mod * 0.45 + hiss * 0.55) * np.sin(np.pi * t / dur_s)
    stereo = _stereo_widen(mono.astype(np.float32), spread_ms=6.0, width=0.55)
    # Mechanical cassette click at the end of rewind
    click_start = max(0, n - int(0.05 * SR))
    c_len = min(int(0.035 * SR), n - click_start)
    ct = np.linspace(0.0, c_len / SR, c_len)
    click = np.sin(2.0 * np.pi * 180.0 * ct) * np.exp(-ct * 110.0) * 0.85
    stereo[click_start : click_start + c_len, :] += click[:, None].astype(np.float32)
    peak = np.max(np.abs(stereo)) + 1e-6
    return (stereo / peak * amp).astype(np.float32)


def _synth_kick_grid(dur_s: float, start_s: float, bpm: float, amp: float = 0.30, funk_groove: bool = False) -> np.ndarray:
    total_n = int(dur_s * SR)
    out = np.zeros((total_n, 2), dtype=np.float32)
    beat_s = 60.0 / bpm
    if funk_groove:
        # Classic Brazilian funk tamborzão 16th pattern offsets within 2 beats
        step_beats = [0.0, 0.75, 1.5, 2.0, 2.75, 3.25]
        cycle = 4.0 * beat_s
        t_pos = start_s
        while t_pos < dur_s - 0.15:
            for sb in step_beats:
                pos = t_pos + sb * beat_s
                if pos >= dur_s - 0.10:
                    break
                idx = int(pos * SR)
                k = _synth_sub_drop(0.24, f_start=112.0, f_end=44.0, amp=amp)
                ln = min(len(k), total_n - idx)
                if ln > 0:
                    out[idx : idx + ln] += k[:ln]
            t_pos += cycle
    else:
        t_pos = start_s
        while t_pos < dur_s - 0.15:
            idx = int(t_pos * SR)
            k = _synth_sub_drop(0.26, f_start=105.0, f_end=46.0, amp=amp)
            ln = min(len(k), total_n - idx)
            if ln > 0:
                out[idx : idx + ln] += k[:ln]
            t_pos += beat_s
    return np.clip(out, -0.95, 0.95).astype(np.float32)


def _place(dst: np.ndarray, src: np.ndarray, offset_s: float) -> None:
    idx = max(0, int(offset_s * SR))
    ln = min(len(src), len(dst) - idx)
    if ln > 0:
        dst[idx : idx + ln] += src[:ln]


def _in_stop_window(t_s: float, stop_window: tuple[float, float] | None) -> bool:
    return stop_window is not None and stop_window[0] <= t_s < stop_window[1]


def _synth_snare_clap(amp: float = 0.24, gate_reverb: bool = False, seed: int = 19) -> np.ndarray:
    dur_s = 0.34 if gate_reverb else 0.22
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    body = np.sin(2.0 * np.pi * (205.0 - 55.0 * np.minimum(1.0, t / 0.04)) * t) * np.exp(-t * 28.0)
    rng = np.random.default_rng(seed)
    noise_l = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 950.0, 7200.0, order=2)
    noise_r = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 950.0, 7200.0, order=2)
    if gate_reverb:
        tail_env = np.where(t < 0.23, 0.78 + 0.22 * np.exp(-t * 9.0), np.exp(-(t - 0.23) * 55.0))
    else:
        tail_env = np.exp(-t * 17.5)
    l = body * 0.52 + noise_l * tail_env * 0.65
    r = body * 0.52 + noise_r * tail_env * 0.65
    st = np.stack([l, r], axis=1).astype(np.float32)
    peak = float(np.max(np.abs(st))) + 1e-6
    return (st / peak * amp).astype(np.float32)


def _synth_hihat(closed: bool = True, amp: float = 0.13, seed: int = 31) -> np.ndarray:
    dur_s = 0.065 if closed else 0.20
    n = int(dur_s * SR)
    t = np.linspace(0.0, dur_s, n, dtype=np.float64)
    rng = np.random.default_rng(seed)
    noise = _butter_highpass(rng.normal(0.0, 1.0, n).astype(np.float32), 6200.0, order=2)
    decay = np.exp(-t * (65.0 if closed else 18.0)) * np.minimum(1.0, t / 0.002)
    mono = (noise * decay).astype(np.float32)
    st = _stereo_widen(mono, spread_ms=3.5, width=0.55)
    peak = float(np.max(np.abs(st))) + 1e-6
    return (st / peak * amp).astype(np.float32)


def _synth_reverse_cymbal(dur_s: float = 0.65, amp: float = 0.24, seed: int = 44) -> np.ndarray:
    n = int(dur_s * SR)
    t = np.linspace(0.0, 1.0, n, dtype=np.float32)
    rng = np.random.default_rng(seed)
    noise_l = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 2400.0, 11500.0, order=2)
    noise_r = _butter_bandpass(rng.normal(0.0, 1.0, n).astype(np.float32), 2400.0, 11500.0, order=2)
    swell = (t ** 3.2) * np.cos(np.clip((t - 0.94) / 0.06, 0.0, 1.0) * 0.5 * np.pi)
    st = np.stack([noise_l, noise_r], axis=1) * swell[:, None]
    peak = float(np.max(np.abs(st))) + 1e-6
    return (st / peak * amp).astype(np.float32)


def _synth_drum_groove(
    total_s: float,
    start_s: float,
    bpm: float,
    stop_window: tuple[float, float] | None = None,
    style: str = "club",
    amp: float = 0.28,
) -> np.ndarray:
    """Renders multi-piece stereo drums (kick + snare/clap + hi-hats) with beat-stop support."""
    total_n = int(total_s * SR)
    out = np.zeros((total_n, 2), dtype=np.float32)
    beat_s = 60.0 / bpm
    bar_beats = 4
    t_pos = start_s
    snare = _synth_snare_clap(amp=amp * 0.85, gate_reverb=(style == "80s"))
    hat_c = _synth_hihat(closed=True, amp=amp * 0.42)
    hat_o = _synth_hihat(closed=False, amp=amp * 0.46)
    beat_idx = 0
    while t_pos < total_s - 0.08:
        if not _in_stop_window(t_pos, stop_window):
            if style == "baile":
                for sb in (0.0, 0.75, 1.5, 2.0, 2.75, 3.25):
                    p = t_pos + sb * beat_s
                    if p < total_s - 0.08 and not _in_stop_window(p, stop_window):
                        _place(out, _synth_sub_drop(0.24, 114.0, 44.0, amp=amp), p)
                for sb in (1.0, 3.0):
                    p = t_pos + sb * beat_s
                    if p < total_s - 0.08 and not _in_stop_window(p, stop_window):
                        _place(out, snare, p)
                for h in range(8):
                    p = t_pos + (h * 0.5) * beat_s
                    if p < total_s - 0.05 and not _in_stop_window(p, stop_window):
                        _place(out, hat_c if h % 2 == 0 else hat_o, p)
            elif style in ("80s", "fm_rock"):
                b_in_bar = beat_idx % bar_beats
                if b_in_bar in (0, 2) or (style == "fm_rock" and b_in_bar == 1):
                    _place(out, _synth_sub_drop(0.24, 108.0, 46.0, amp=amp), t_pos)
                if b_in_bar in (1, 3):
                    _place(out, snare, t_pos)
                p_half = t_pos + 0.5 * beat_s
                _place(out, hat_c, t_pos)
                if p_half < total_s - 0.05 and not _in_stop_window(p_half, stop_window):
                    _place(out, hat_o if b_in_bar == 3 else hat_c, p_half)
            else:
                # 4-on-the-floor club groove with crisp backbeat clap & off-beat hat
                b_in_bar = beat_idx % bar_beats
                _place(out, _synth_sub_drop(0.24, 106.0, 45.0, amp=amp), t_pos)
                if b_in_bar in (1, 3):
                    _place(out, snare, t_pos)
                p_off = t_pos + 0.5 * beat_s
                if p_off < total_s - 0.05 and not _in_stop_window(p_off, stop_window):
                    _place(out, hat_o, p_off)
        t_pos += beat_s * (4.0 if style == "baile" else 1.0)
        beat_idx += 4 if style == "baile" else 1
    return np.clip(out, -0.95, 0.95).astype(np.float32)


def _synth_chord_progression(
    total_s: float,
    start_s: float,
    chords: list[list[float]],
    chord_dur_s: float,
    amp: float = 0.26,
    lpf_hz: float = 2800.0,
    epiano: bool = False,
) -> np.ndarray:
    """Plays an evolving multi-chord progression with smooth stereo detune & crossfades."""
    total_n = int(total_s * SR)
    out = np.zeros((total_n, 2), dtype=np.float32)
    t_pos = start_s
    c_idx = 0
    while t_pos < total_s - 0.05:
        dur = min(chord_dur_s + 0.22, total_s - t_pos)
        freqs = chords[c_idx % len(chords)]
        if epiano:
            n = int(dur * SR)
            t = np.linspace(0.0, dur, n, dtype=np.float64)
            left = np.zeros(n, dtype=np.float64)
            right = np.zeros(n, dtype=np.float64)
            for idx, f in enumerate(freqs):
                bell = 0.25 * np.sin(2.0 * np.pi * f * 3.0 * t) * np.exp(-t * 9.0)
                tone_l = (np.sin(2.0 * np.pi * f * 0.998 * t) + 0.28 * np.sin(4.0 * np.pi * f * t) + bell) * np.exp(-t * 1.45)
                tone_r = (np.sin(2.0 * np.pi * f * 1.002 * t) + 0.28 * np.sin(4.0 * np.pi * f * t) + bell) * np.exp(-t * 1.45)
                pan = -0.30 + 0.60 * (idx / max(1, len(freqs) - 1))
                left += tone_l * np.cos((pan + 1.0) * 0.25 * np.pi)
                right += tone_r * np.sin((pan + 1.0) * 0.25 * np.pi)
            st = np.stack([left, right], axis=1).astype(np.float32)
            st = _butter_lowpass(st, lpf_hz, order=2)
            st *= _env_fade(n, attack_s=0.015, release_s=min(0.28, dur * 0.35))[:, None]
            pk = float(np.max(np.abs(st))) + 1e-6
            st = (st / pk * amp).astype(np.float32)
        else:
            st = _synth_pad_chord(
                dur,
                freqs,
                amp=amp,
                lpf_hz=lpf_hz,
                attack_s=0.09,
                release_s=min(0.32, dur * 0.38),
            )
        _place(out, st, t_pos)
        t_pos += chord_dur_s
        c_idx += 1
    return np.clip(out, -0.95, 0.95).astype(np.float32)


def _synth_bassline(
    total_s: float,
    start_s: float,
    roots_hz: list[float],
    bpm: float,
    chord_beats: int = 4,
    amp: float = 0.28,
    stop_window: tuple[float, float] | None = None,
) -> np.ndarray:
    """Synthesizes a warm octave/pumping synth bass locked to the chord progression."""
    total_n = int(total_s * SR)
    out = np.zeros((total_n, 2), dtype=np.float32)
    beat_s = 60.0 / bpm
    step_s = 0.5 * beat_s
    t_pos = start_s
    step_idx = 0
    while t_pos < total_s - 0.05:
        if not _in_stop_window(t_pos, stop_window):
            chord_idx = (step_idx // (chord_beats * 2)) % len(roots_hz)
            f0 = roots_hz[chord_idx] * (2.0 if (step_idx % 4 == 3) else 1.0)
            dur = min(step_s * 0.92, total_s - t_pos)
            n = max(64, int(dur * SR))
            t = np.linspace(0.0, dur, n, dtype=np.float64)
            wave = np.sin(2.0 * np.pi * f0 * t) + 0.36 * np.sin(4.0 * np.pi * f0 * t)
            env = np.minimum(1.0, t / 0.008) * np.exp(-t * 5.2)
            # Subtle sidechain pump on downbeat 8th notes
            pump = 0.62 if (step_idx % 2 == 0) else 1.0
            mono = (np.tanh(wave * 1.1) * env * pump * amp).astype(np.float32)
            st = np.stack([mono, mono], axis=1)
            _place(out, st, t_pos)
        t_pos += step_s
        step_idx += 1
    return np.clip(out, -0.95, 0.95).astype(np.float32)


def _synth_vinyl_crackle(total_n: int, amp: float = 0.05, seed: int = 91) -> np.ndarray:
    rng = np.random.default_rng(seed)
    base = _butter_bandpass(rng.normal(0.0, 0.25, total_n).astype(np.float32), 600.0, 5200.0, order=2)
    pops = (rng.random(total_n) < 0.0014).astype(np.float32) * rng.uniform(-1.0, 1.0, total_n).astype(np.float32)
    pops = _butter_highpass(pops, 1200.0, order=2)
    mono = base * 0.25 + pops * 0.85
    st = _stereo_widen(mono, spread_ms=5.0, width=0.5)
    pk = float(np.max(np.abs(st))) + 1e-6
    return (st / pk * amp).astype(np.float32)


def _synth_distant_thunder(total_n: int, offset_s: float, amp: float = 0.22, seed: int = 92) -> np.ndarray:
    out = np.zeros((total_n, 2), dtype=np.float32)
    start = int(offset_s * SR)
    if start >= total_n:
        return out
    ln = min(int(3.2 * SR), total_n - start)
    t = np.linspace(0.0, ln / SR, ln, dtype=np.float32)
    rng = np.random.default_rng(seed)
    rumble_l = _butter_lowpass(rng.normal(0.0, 1.0, ln).astype(np.float32), 180.0, order=2)
    rumble_r = _butter_lowpass(rng.normal(0.0, 1.0, ln).astype(np.float32), 180.0, order=2)
    env = np.minimum(1.0, t / 0.22) * np.exp(-t * 1.15)
    st = np.stack([rumble_l, rumble_r], axis=1) * env[:, None]
    pk = float(np.max(np.abs(st))) + 1e-6
    out[start : start + ln] = (st / pk * amp).astype(np.float32)
    return out


def build_bed(
    preset: StationPreset,
    total_s: float,
    voice_start_s: float,
    beat_stop_window: tuple[float, float] | None = None,
) -> np.ndarray:
    total_n = int(total_s * SR)
    bed = np.zeros((total_n, 2), dtype=np.float32)
    kind = preset.bed_builder
    hit_s = max(0.0, voice_start_s - 0.05)

    # If a dramatic beat stop precedes the final punchline, add a reverse cymbal + post-stop drop!
    def _apply_dramatic_stop_fx(stop_win: tuple[float, float] | None, f_root: float) -> None:
        if stop_win is None:
            return
        t0, t1 = stop_win
        rev_dur = max(0.32, min(0.70, t1 - t0))
        _place(bed, _synth_reverse_cymbal(rev_dur, amp=0.28), max(0.0, t1 - rev_dur))
        _place(bed, _synth_sub_drop(1.15, 96.0, 34.0, amp=0.58), max(0.0, t1 - 0.02))
        _place(bed, _synth_chime(t1, total_n, [f_root * 2.0, f_root * 3.0, f_root * 4.0], amp=0.22), 0.0)

    if kind == "cdr2000":
        # Upbeat 122 BPM Jovem Pan FM pop/rock/dance 4-chord progression (Am - F - C - G)
        bpm = 122.0
        beat_s = 60.0 / bpm
        chords = [
            [220.0, 261.63, 329.63, 440.0],
            [174.61, 220.0, 261.63, 349.23],
            [196.0, 261.63, 329.63, 392.0],
            [196.0, 246.94, 293.66, 392.0],
        ]
        _place(bed, _synth_riser(max(0.45, voice_start_s + 0.08), 320.0, 7600.0, amp=0.34, rng_seed=1), 0.0)
        _place(bed, _synth_sub_drop(1.10, 98.0, 36.0, amp=0.50), hit_s)
        _place(bed, _synth_chime(hit_s, total_n, [880.0, 1108.73, 1318.51, 1760.0], amp=0.20), 0.0)
        bed += _synth_chord_progression(total_s, hit_s, chords, chord_dur_s=4.0 * beat_s, amp=0.28, lpf_hz=3400.0)
        bed += _synth_bassline(total_s, hit_s, [110.0, 87.31, 98.0, 98.0], bpm=bpm, amp=0.28, stop_window=beat_stop_window)
        bed += _synth_drum_groove(total_s, hit_s, bpm=bpm, stop_window=beat_stop_window, style="fm_rock", amp=0.28)
        _apply_dramatic_stop_fx(beat_stop_window, 220.0)

    elif kind == "rewind":
        # 108 BPM 80s Synthwave tape rewind + gated snare + retro chords (Dm - Bb - F - C)
        bpm = 108.0
        beat_s = 60.0 / bpm
        chords = [
            [146.83, 220.0, 261.63, 349.23],
            [174.61, 233.08, 293.66, 349.23],
            [174.61, 220.0, 261.63, 349.23],
            [196.0, 261.63, 329.63, 392.0],
        ]
        _place(bed, _synth_tape_rewind(max(0.55, voice_start_s - 0.04), amp=0.40), 0.0)
        _place(bed, _synth_chime(hit_s, total_n, [587.33, 698.46, 880.0], amp=0.18), 0.0)
        bed += _synth_chord_progression(total_s, hit_s, chords, chord_dur_s=4.0 * beat_s, amp=0.28, lpf_hz=2300.0)
        bed += _synth_bassline(total_s, hit_s, [73.42, 116.54, 87.31, 98.0], bpm=bpm, amp=0.26, stop_window=beat_stop_window)
        bed += _synth_drum_groove(total_s, hit_s, bpm=bpm, stop_window=beat_stop_window, style="80s", amp=0.25)
        _apply_dramatic_stop_fx(beat_stop_window, 174.61)

    elif kind == "subzero":
        bpm = 140.0
        beat_s = 60.0 / bpm
        chords = [
            [110.0, 164.81, 220.0, 261.63],
            [116.54, 174.61, 233.08, 293.66],
            [98.0, 146.83, 196.0, 246.94],
        ]
        _place(bed, _synth_riser(max(0.42, voice_start_s + 0.06), 180.0, 5200.0, amp=0.34, rng_seed=3), 0.0)
        _place(bed, _synth_sub_drop(1.35, 84.0, 31.0, amp=0.60), hit_s)
        bed += _synth_chord_progression(total_s, hit_s, chords, chord_dur_s=4.0 * beat_s, amp=0.26, lpf_hz=1850.0)
        bed += _synth_bassline(total_s, hit_s, [55.0, 58.27, 49.0], bpm=bpm, amp=0.32, stop_window=beat_stop_window)
        bed += _synth_drum_groove(total_s, hit_s, bpm=bpm, stop_window=beat_stop_window, style="80s", amp=0.28)
        _apply_dramatic_stop_fx(beat_stop_window, 110.0)

    elif kind == "afterhours":
        # 124 BPM Club House / Jovem Pan Na Balada (Em - C - G - D) with punchy sidechain & drop!
        bpm = 124.0
        beat_s = 60.0 / bpm
        chords = [
            [164.81, 246.94, 329.63, 392.0],
            [196.0, 261.63, 329.63, 493.88],
            [196.0, 246.94, 293.66, 392.0],
            [146.83, 220.0, 293.66, 369.99],
        ]
        _place(bed, _synth_riser(max(0.45, voice_start_s + 0.08), 260.0, 6800.0, amp=0.34, rng_seed=4), 0.0)
        _place(bed, _synth_sub_drop(1.10, 94.0, 36.0, amp=0.52), hit_s)
        bed += _synth_chord_progression(total_s, hit_s, chords, chord_dur_s=4.0 * beat_s, amp=0.28, lpf_hz=3000.0)
        bed += _synth_bassline(total_s, hit_s, [82.41, 65.41, 98.0, 73.42], bpm=bpm, amp=0.30, stop_window=beat_stop_window)
        bed += _synth_drum_groove(total_s, hit_s, bpm=bpm, stop_window=beat_stop_window, style="club", amp=0.29)
        _apply_dramatic_stop_fx(beat_stop_window, 164.81)

    elif kind == "brasilidades":
        # Warm MPB/Bossa Rhodes progression + acoustic shimmer (Gmaj7 - Em7 - Am7 - D9)
        chords = [
            [196.0, 246.94, 293.66, 369.99],
            [164.81, 246.94, 293.66, 392.0],
            [220.0, 261.63, 329.63, 392.0],
            [146.83, 220.0, 261.63, 329.63],
        ]
        _place(bed, _synth_chime(0.05, total_n, [523.25, 659.25, 783.99, 987.77], amp=0.20), 0.0)
        bed += _synth_chord_progression(total_s, 0.05, chords, chord_dur_s=2.0, amp=0.28, lpf_hz=2600.0, epiano=True)
        bed += _synth_bassline(total_s, 0.05, [98.0, 82.41, 110.0, 73.42], bpm=98.0, amp=0.22, stop_window=beat_stop_window)

    elif kind == "baile":
        # 130 BPM Funk / Paredão Tamborzão + crisp hats + deep 808 sub
        bpm = 130.0
        beat_s = 60.0 / bpm
        chords = [
            [164.81, 246.94, 329.63],
            [174.61, 261.63, 349.23],
        ]
        _place(bed, _synth_riser(max(0.35, voice_start_s + 0.06), 340.0, 6000.0, amp=0.30, rng_seed=6), 0.0)
        _place(bed, _synth_sub_drop(1.15, 98.0, 36.0, amp=0.56), hit_s)
        bed += _synth_chord_progression(total_s, hit_s, chords, chord_dur_s=4.0 * beat_s, amp=0.20, lpf_hz=2100.0)
        bed += _synth_bassline(total_s, hit_s, [55.0, 58.27], bpm=bpm, amp=0.30, stop_window=beat_stop_window)
        bed += _synth_drum_groove(total_s, hit_s, bpm=bpm, stop_window=beat_stop_window, style="baile", amp=0.30)
        _apply_dramatic_stop_fx(beat_stop_window, 164.81)

    elif kind == "modofoco":
        bpm = 136.0
        _place(bed, _synth_sub_drop(0.80, 110.0, 42.0, amp=0.54), 0.04)
        bed += _synth_drum_groove(total_s, hit_s, bpm=bpm, stop_window=beat_stop_window, style="club", amp=0.27)
        bed += _synth_bassline(total_s, hit_s, [73.42, 82.41], bpm=bpm, amp=0.26, stop_window=beat_stop_window)

    elif kind == "podcast_abertura":
        chords = [
            [110.0, 164.81, 220.0, 277.18, 329.63],
            [146.83, 220.0, 277.18, 329.63],
            [164.81, 246.94, 329.63, 415.30],
            [110.0, 164.81, 220.0, 277.18],
        ]
        _place(bed, _synth_riser(0.70, 200.0, 3600.0, amp=0.20, rng_seed=8), 0.0)
        _place(bed, _synth_sub_drop(1.25, 76.0, 35.0, amp=0.38), 0.55)
        _place(bed, _synth_chime(0.45, total_n, [440.0, 554.37, 659.25, 830.61], amp=0.18), 0.0)
        bed += _synth_chord_progression(total_s, 0.0, chords, chord_dur_s=2.6, amp=0.28, lpf_hz=2600.0, epiano=True)

    elif kind == "podcast_encerramento":
        chords = [
            [146.83, 220.0, 277.18, 329.63],
            [110.0, 164.81, 220.0, 277.18],
        ]
        _place(bed, _synth_chime(0.06, total_n, [659.25, 554.37, 440.0], amp=0.18), 0.0)
        bed += _synth_chord_progression(total_s, 0.0, chords, chord_dur_s=2.4, amp=0.25, lpf_hz=2200.0, epiano=True)

    elif kind == "forro":
        bpm = 128.0
        beat_s = 60.0 / bpm
        chords = [
            [146.83, 220.0, 293.66, 369.99],
            [110.0, 164.81, 220.0, 277.18],
            [196.0, 246.94, 293.66, 392.0],
        ]
        _place(bed, _synth_riser(max(0.35, voice_start_s + 0.05), 300.0, 5200.0, amp=0.24, rng_seed=10), 0.0)
        _place(bed, _synth_chime(hit_s, total_n, [587.33, 739.99, 880.0], amp=0.20), 0.0)
        bed += _synth_chord_progression(total_s, hit_s, chords, chord_dur_s=4.0 * beat_s, amp=0.26, lpf_hz=2800.0)
        bed += _synth_bassline(total_s, hit_s, [73.42, 55.0, 98.0], bpm=bpm, amp=0.26, stop_window=beat_stop_window)
        bed += _synth_drum_groove(total_s, hit_s, bpm=bpm, stop_window=beat_stop_window, style="fm_rock", amp=0.24)
        _apply_dramatic_stop_fx(beat_stop_window, 146.83)

    elif kind == "chuva":
        # Rich late-night lo-fi atmosphere: stereo rain + distant thunder + vinyl + 4-chord Rhodes
        rng = np.random.default_rng(11)
        rain_l = _butter_bandpass(rng.normal(0.0, 1.0, total_n).astype(np.float32), 260.0, 4200.0, order=2)
        rain_r = _butter_bandpass(rng.normal(0.0, 1.0, total_n).astype(np.float32), 260.0, 4200.0, order=2)
        rain = np.stack([rain_l, rain_r], axis=1)
        rain *= _env_fade(total_n, attack_s=0.35, release_s=1.0)[:, None]
        rain = rain / (np.max(np.abs(rain)) + 1e-6) * 0.17
        bed += rain
        bed += _synth_vinyl_crackle(total_n, amp=0.06)
        bed += _synth_distant_thunder(total_n, 0.25, amp=0.22)
        if total_s > 6.5:
            bed += _synth_distant_thunder(total_n, max(3.5, total_s * 0.55), amp=0.16, seed=93)
        chords = [
            [130.81, 196.0, 246.94, 311.13],  # Cm9 moody
            [174.61, 207.65, 261.63, 311.13],  # Fm7
            [155.56, 196.0, 233.08, 293.66],   # Ebmaj7
            [196.0, 233.08, 293.66, 349.23],   # Gm7
        ]
        bed += _synth_chord_progression(total_s, 0.15, chords, chord_dur_s=2.45, amp=0.27, lpf_hz=1950.0, epiano=True)
        _place(bed, _synth_chime(0.30, total_n, [523.25, 622.25, 783.99], amp=0.12), 0.0)

    return np.clip(bed, -0.95, 0.95).astype(np.float32)


def _read_wav_float32(path: Path) -> np.ndarray:
    sr, data = wavfile.read(str(path))
    if data.dtype == np.int16:
        arr = data.astype(np.float32) / 32768.0
    elif data.dtype == np.int32:
        arr = data.astype(np.float32) / 2147483648.0
    else:
        arr = data.astype(np.float32)
    if arr.ndim == 1:
        arr = np.stack([arr, arr], axis=1)
    elif arr.shape[1] > 2:
        arr = arr[:, :2]
    if sr != SR:
        # ffmpeg always converts to SR=48000 beforehand, but keep safe guard
        raise ValueError(f"Expected {SR} Hz wav, got {sr}")
    return arr


def _write_wav_float32(path: Path, data: np.ndarray) -> None:
    clipped = np.clip(data, -0.99, 0.99).astype(np.float32)
    wavfile.write(str(path), SR, clipped)


def _ffmpeg_process_voice(ffmpeg_exe: str, raw_audio: Path, out_wav: Path, reverb_mix: float) -> None:
    """Applies warm non-robotic analog FM broadcast chain to raw mic or TTS audio."""
    # Gentle room sheen before external tail echo
    aecho = ""
    if reverb_mix > 0.05:
        wet = min(0.24, reverb_mix)
        aecho = f",aecho=0.88:0.75:28|47:{wet:.2f}|{wet * 0.65:.2f}"
    af = (
        "silenceremove=start_periods=1:start_duration=0.02:start_threshold=-45dB,"
        "highpass=f=85,"
        "equalizer=f=145:t=q:w=1.1:g=3.0,"
        "equalizer=f=380:t=q:w=1.4:g=-1.8,"
        "equalizer=f=3200:t=q:w=1.6:g=-2.5,"
        "equalizer=f=8500:t=h:w=0.9:g=2.4,"
        "acompressor=threshold=-16dB:ratio=3.5:attack=12:release=140:makeup=3.5,"
        "alimiter=limit=0.92"
        f"{aecho}"
    )
    cmd = [
        ffmpeg_exe,
        "-y",
        "-i",
        str(raw_audio),
        "-af",
        af,
        "-ar",
        str(SR),
        "-ac",
        "2",
        "-c:a",
        "pcm_f32le",
        str(out_wav),
    ]
    res = subprocess.run(cmd, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"ffmpeg voice chain falhou:\n{res.stderr}")


def _trim_voice_tail(voice: np.ndarray, min_hold_s: float = 0.08) -> np.ndarray:
    mono = np.max(np.abs(voice), axis=1)
    peak = float(np.max(mono))
    if peak < 1e-5:
        return voice
    thresh = peak * 0.015  # ~ -36 dB
    active = np.where(mono > thresh)[0]
    if len(active) == 0:
        return voice
    end = min(len(voice), int(active[-1]) + int(min_hold_s * SR))
    out = voice[:end].copy()
    out *= _env_fade(len(out), attack_s=0.012, release_s=0.035)[:, None]
    return out


def _stereo_plate_reverb(sig: np.ndarray, wet: float = 0.22, predelay_ms: float = 24.0) -> np.ndarray:
    """Lush broadcast Stereo Plate Reverb (280..5400 Hz) so voice sounds warm and spatial."""
    if wet <= 0.01 or len(sig) < int(0.1 * SR):
        return sig
    extra = int(1.25 * SR)
    pad = np.zeros((len(sig) + extra, 2), dtype=np.float32)
    pad[: len(sig)] = sig
    src = _butter_bandpass(pad, 280.0, 5400.0, order=2)
    pre = int(predelay_ms * 0.001 * SR)
    taps = [
        (pre + 910, 0.34, -0.55),
        (pre + 1490, 0.28, 0.60),
        (pre + 2270, 0.24, -0.45),
        (pre + 3410, 0.20, 0.50),
        (pre + 4870, 0.16, -0.65),
        (pre + 6790, 0.13, 0.65),
        (pre + 9210, 0.10, -0.40),
        (pre + 12350, 0.075, 0.45),
        (pre + 16200, 0.055, -0.35),
        (pre + 21100, 0.038, 0.35),
    ]
    rev = np.zeros_like(pad)
    for d, g, pan in taps:
        g_l = g * float(np.cos((pan + 1.0) * 0.25 * np.pi))
        g_r = g * float(np.sin((pan + 1.0) * 0.25 * np.pi))
        ln = len(pad) - d
        if ln > 0:
            mono = 0.5 * (src[:ln, 0] + src[:ln, 1])
            rev[d : d + ln, 0] += mono * g_l
            rev[d : d + ln, 1] += mono * g_r
    out = pad + rev * wet
    return np.clip(out, -0.98, 0.98).astype(np.float32)


def _apply_hook_doubler(voice: np.ndarray, tail_s: float = 1.45, mix: float = 0.32) -> np.ndarray:
    """Adds wide Jovem Pan FM stereo vocal doubler on the final station hook/punchline."""
    if mix <= 0.01 or len(voice) < int(0.4 * SR):
        return voice
    tail_n = min(len(voice), int(tail_s * SR))
    win = np.zeros(len(voice), dtype=np.float32)
    win[-tail_n:] = 0.5 - 0.5 * np.cos(np.linspace(0.0, np.pi, tail_n, dtype=np.float32))
    hook = _butter_bandpass(voice * win[:, None], 220.0, 6200.0, order=2)
    d_l = int(0.009 * SR)
    d_r = int(0.016 * SR)
    dbl = np.zeros_like(voice)
    if len(voice) > d_r + 10:
        dbl[d_l:, 0] = hook[:-d_l, 0] * 0.95
        dbl[d_r:, 1] = hook[:-d_r, 1] * 0.95
    return np.clip(voice + dbl * mix, -0.98, 0.98).astype(np.float32)


def _apply_tail_pingpong_echo(
    voice: np.ndarray, delay_ms: float, echo_mix: float
) -> tuple[np.ndarray, int]:
    """Adds Jovem Pan-style ping-pong stereo echo ONLY on the final word/tail."""
    if echo_mix <= 0.02 or len(voice) < int(0.4 * SR):
        return voice, len(voice)

    tail_len = min(len(voice), int(0.70 * SR))
    start_tail = len(voice) - tail_len
    win = np.zeros(len(voice), dtype=np.float32)
    win[start_tail:] = 0.5 - 0.5 * np.cos(np.linspace(0.0, np.pi, tail_len, dtype=np.float32))

    tail_src = voice * win[:, None]
    tail_src = _butter_bandpass(tail_src, 380.0, 4400.0, order=2)

    d1 = int(delay_ms * 0.001 * SR)
    d2 = d1 * 2
    d3 = d1 * 3
    extra = d3 + int(0.35 * SR)
    out = np.zeros((len(voice) + extra, 2), dtype=np.float32)
    out[: len(voice)] = voice

    src_mono = 0.5 * (tail_src[:, 0] + tail_src[:, 1])
    taps = [
        (d1, 0, 0.38 * echo_mix),
        (d1, 1, 0.15 * echo_mix),
        (d2, 1, 0.24 * echo_mix),
        (d2, 0, 0.09 * echo_mix),
        (d3, 0, 0.12 * echo_mix),
        (d3, 1, 0.06 * echo_mix),
    ]
    for delay_samp, ch, gain in taps:
        s0 = delay_samp
        s1 = min(len(out), s0 + len(src_mono))
        ln = s1 - s0
        if ln > 0:
            out[s0:s1, ch] += src_mono[:ln] * gain
    return out, len(voice)


def _sidechain_duck_envelope(voice_placed: np.ndarray, duck_floor: float) -> np.ndarray:
    mono_abs = np.max(np.abs(voice_placed), axis=1)
    # Smooth RMS detector
    win = max(1, int(0.030 * SR))
    sq = np.convolve(mono_abs * mono_abs, np.ones(win, dtype=np.float32) / win, mode="same")
    rms = np.sqrt(np.maximum(0.0, sq))
    active = np.clip((rms - 0.020) / 0.065, 0.0, 1.0)
    # Fast attack, musical release so bed breathes back smoothly between phrases!
    att_a = float(np.exp(-1.0 / (0.035 * SR)))
    rel_a = float(np.exp(-1.0 / (0.280 * SR)))
    env = np.empty_like(active)
    cur = 0.0
    for i, x in enumerate(active):
        xf = float(x)
        a = att_a if xf > cur else rel_a
        cur = a * cur + (1.0 - a) * xf
        env[i] = cur
    return (1.0 - (1.0 - duck_floor) * env).astype(np.float32)


def _encode_mix_to_mp3(
    ffmpeg_exe: str, mix_wav: Path, out_mp3: Path, title: str, artist: str
) -> None:
    out_mp3.parent.mkdir(parents=True, exist_ok=True)
    cmd = [
        ffmpeg_exe,
        "-y",
        "-i",
        str(mix_wav),
        "-af",
        "loudnorm=I=-14:TP=-1.2:LRA=9",
        "-ar",
        str(SR),
        "-ac",
        "2",
        "-c:a",
        "libmp3lame",
        "-b:a",
        "256k",
        "-id3v2_version",
        "3",
        "-metadata",
        f"title={title}",
        "-metadata",
        f"artist={artist}",
        str(out_mp3),
    ]
    res = subprocess.run(cmd, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"ffmpeg encode mp3 falhou:\n{res.stderr}")


def master_vinheta_segments(
    ffmpeg_exe: str,
    segments: list[tuple[Path, float]],
    preset_key: str,
    out_mp3: Path,
    dramatic_stop_before_last: bool = False,
    title: str | None = None,
    artist: str = "ViceWaves Radio",
) -> None:
    """Masters 1..N voice phrase segments with natural pauses, Stereo Plate Reverb, hook doubler, and lush bed."""
    if not segments:
        raise ValueError("Nenhum segmento de voz informado.")
    if preset_key not in STATION_PRESETS:
        raise ValueError(f"Preset desconhecido: {preset_key}")
    preset = STATION_PRESETS[preset_key]

    with tempfile.TemporaryDirectory(prefix="vw_vinheta_") as td:
        tdir = Path(td)
        processed: list[tuple[np.ndarray, float, int]] = []
        for idx, (seg_path, pause_after_s) in enumerate(segments):
            proc_wav = tdir / f"voice_proc_{idx}.wav"
            _ffmpeg_process_voice(ffmpeg_exe, seg_path, proc_wav, preset.reverb_mix)
            v_clean = _trim_voice_tail(_read_wav_float32(proc_wav), min_hold_s=0.09)
            pk = float(np.max(np.abs(v_clean))) + 1e-6
            v_clean = v_clean / pk * 0.84
            processed.append((v_clean, max(0.0, float(pause_after_s)), len(v_clean)))

        # Compute timeline positions
        cursor_idx = int(preset.intro_lead_s * SR)
        placed_segs: list[tuple[np.ndarray, int, int]] = []
        for idx, (v_clean, pause_s, dry_len) in enumerate(processed):
            seg_audio = v_clean
            if idx == len(processed) - 1:
                if preset.echo_mix > 0.30:
                    seg_audio = _apply_hook_doubler(seg_audio, tail_s=1.40, mix=0.30)
                seg_audio, dry_len = _apply_tail_pingpong_echo(
                    seg_audio, preset.echo_delay_ms, preset.echo_mix
                )
            start_idx = cursor_idx
            placed_segs.append((seg_audio, start_idx, dry_len))
            cursor_idx = start_idx + dry_len + int(pause_s * SR)

        last_seg, last_start_idx, last_dry_len = placed_segs[-1]
        tail_idx = int(preset.tail_pad_s * SR)
        total_n = max(
            last_start_idx + len(last_seg) + int(0.30 * SR),
            last_start_idx + last_dry_len + tail_idx,
        )
        total_s = total_n / SR

        voice_dry_track = np.zeros((total_n, 2), dtype=np.float32)
        for seg_audio, start_idx, _ in placed_segs:
            ln = min(len(seg_audio), total_n - start_idx)
            if ln > 0:
                voice_dry_track[start_idx : start_idx + ln] += seg_audio[:ln]

        # Apply cohesive Studio Stereo Plate Reverb across the entire vocal performance
        voice_wet = _stereo_plate_reverb(
            voice_dry_track, wet=max(0.16, preset.reverb_mix), predelay_ms=24.0
        )
        voice_track = voice_wet[:total_n]

        beat_stop_window: tuple[float, float] | None = None
        if dramatic_stop_before_last and len(placed_segs) >= 2:
            t_last = last_start_idx / SR
            beat_stop_window = (max(preset.intro_lead_s + 0.4, t_last - 0.68), t_last)

        bed = build_bed(preset, total_s, preset.intro_lead_s, beat_stop_window=beat_stop_window)
        if len(bed) < total_n:
            pad = np.zeros((total_n, 2), dtype=np.float32)
            pad[: len(bed)] = bed
            bed = pad
        else:
            bed = bed[:total_n]

        duck = _sidechain_duck_envelope(voice_track, preset.duck_floor)
        bed *= duck[:, None]
        bed *= _env_fade(total_n, attack_s=0.018, release_s=0.80)[:, None]

        v_peak = float(np.max(np.abs(voice_track))) + 1e-6
        voice_norm = voice_track / v_peak * 0.84
        mixed = np.tanh((voice_norm + bed * 0.88) * 0.94).astype(np.float32)

        mix_wav = tdir / "mix.wav"
        _write_wav_float32(mix_wav, mixed)
        _encode_mix_to_mp3(
            ffmpeg_exe=ffmpeg_exe,
            mix_wav=mix_wav,
            out_mp3=out_mp3,
            title=title or out_mp3.stem,
            artist=artist,
        )


def master_vinheta(
    ffmpeg_exe: str,
    raw_voice_path: Path,
    preset_key: str,
    out_mp3: Path,
    title: str | None = None,
    artist: str = "ViceWaves Radio",
) -> None:
    master_vinheta_segments(
        ffmpeg_exe=ffmpeg_exe,
        segments=[(raw_voice_path, 0.0)],
        preset_key=preset_key,
        out_mp3=out_mp3,
        dramatic_stop_before_last=False,
        title=title,
        artist=artist,
    )


@dataclasses.dataclass(frozen=True)
class DemoSpec:
    filename: str
    preset: str
    voice: str
    rate: str
    pitch: str
    text: str
    title: str
    artist: str


DEMO_SPECS: list[DemoSpec] = [
    DemoSpec(
        filename="01_CDR_2000__JovemPan_ID.mp3",
        preset="cdr2000",
        voice="pt-BR-AntonioNeural",
        rate="+5%",
        pitch="+0Hz",
        text="Direto do seu porta-CDs, só os clássicos que marcaram época... Você está na CD-R Dois Mil!",
        title="Chamada CD-R 2000",
        artist="CD-R 2000 FM",
    ),
    DemoSpec(
        filename="02_Rewind_80_90__Fita_K7.mp3",
        preset="rewind",
        voice="pt-BR-ThalitaMultilingualNeural",
        rate="-2%",
        pitch="+0Hz",
        text="Rebobina a fita e aumenta o som... Os maiores flashbacks estão aqui, na Rewind Oitenta e Noventa!",
        title="Flashback Fita K7",
        artist="Rewind 80/90",
    ),
    DemoSpec(
        filename="04_Afterhours__noite_receba__Starboy.mp3",
        preset="afterhours",
        voice="pt-BR-AntonioNeural",
        rate="+4%",
        pitch="-1Hz",
        text="A madrugada caiu em Vice City e você já tá na pista... Então segura essa pedrada na Afterhours... Receba!",
        title="Noite Receba",
        artist="Afterhours FM",
    ),
    DemoSpec(
        filename="06_Baile_da_Rua__Paredao_DJ.mp3",
        preset="baile",
        voice="pt-BR-AntonioNeural",
        rate="+7%",
        pitch="+1Hz",
        text="Aumenta o grave, abre o vidro e deixa tremer o asfalto... É o Baile da Rua!",
        title="Paredão Baile da Rua",
        artist="Baile da Rua",
    ),
    DemoSpec(
        filename="11_Chuva_e_Madrugada__Clima_Chuva.mp3",
        preset="chuva",
        voice="pt-BR-FranciscaNeural",
        rate="-8%",
        pitch="-3Hz",
        text="A chuva lá fora, a estrada tranquila... Respira fundo e curte o momento, na Chuva e Madrugada.",
        title="Clima de Chuva",
        artist="Chuva & Madrugada",
    ),
    DemoSpec(
        filename="08_Estudio_Talk__Abertura_Podcast.mp3",
        preset="podcast_abertura",
        voice="pt-BR-ThalitaMultilingualNeural",
        rate="+1%",
        pitch="+0Hz",
        text="Fala galera! Começa agora mais um episódio do Estúdio Talk... Aumenta o volume e vem com a gente!",
        title="Abertura Estúdio Talk",
        artist="Estúdio Talk",
    ),
]


async def _synth_edge_tts(spec: DemoSpec, out_mp3: Path) -> None:
    import edge_tts

    comm = edge_tts.Communicate(
        spec.text,
        voice=spec.voice,
        rate=spec.rate,
        pitch=spec.pitch,
    )
    await comm.save(str(out_mp3))


async def run_demo(ffmpeg_exe: str, out_dir: Path) -> list[Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    generated: list[Path] = []
    with tempfile.TemporaryDirectory(prefix="vw_tts_") as td:
        tdir = Path(td)
        for spec in DEMO_SPECS:
            raw_tts = tdir / f"{spec.filename}.raw.mp3"
            await _synth_edge_tts(spec, raw_tts)
            dest = out_dir / spec.filename
            master_vinheta(
                ffmpeg_exe=ffmpeg_exe,
                raw_voice_path=raw_tts,
                preset_key=spec.preset,
                out_mp3=dest,
                title=spec.title,
                artist=spec.artist,
            )
            generated.append(dest)
            print(f"[OK] {dest}")
    return generated


def main() -> int:
    parser = argparse.ArgumentParser(description="ViceWaves Vinheta Studio")
    parser.add_argument("--list-presets", action="store_true", help="Lista os presets de radio")
    parser.add_argument("--demo", action="store_true", help="Gera 6 vinhetas piloto PT-BR")
    parser.add_argument("--master", type=Path, help="Arquivo de voz gravada (mic) para masterizar")
    parser.add_argument("--preset", type=str, default="cdr2000", help="Preset da estacao")
    parser.add_argument("--out", type=Path, help="Caminho de saida .mp3 (modo --master)")
    parser.add_argument("--out-dir", type=Path, help="Pasta de saida (modo --demo)")
    parser.add_argument("--title", type=str, default=None, help="Titulo ID3 opcional")
    args = parser.parse_args()

    if args.list_presets:
        for k, p in STATION_PRESETS.items():
            print(f"{k:22s} -> {p.label}")
        return 0

    ffmpeg_exe, _ = find_ffmpeg_pair()
    if args.demo:
        if not args.out_dir:
            parser.error("--demo requer --out-dir")
        asyncio.run(run_demo(ffmpeg_exe, args.out_dir))
        return 0

    if args.master:
        if not args.out:
            parser.error("--master requer --out")
        master_vinheta(
            ffmpeg_exe=ffmpeg_exe,
            raw_voice_path=args.master,
            preset_key=args.preset,
            out_mp3=args.out,
            title=args.title,
        )
        print(f"[OK] {args.out}")
        return 0

    parser.print_help()
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
