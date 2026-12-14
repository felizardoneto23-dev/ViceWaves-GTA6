"""Generates 100% original, royalty-free synthetic demo WAV tracks and station.ini configs
for ViceWaves starter stations so every station works immediately out of the box without
distributing any copyrighted audio."""

from __future__ import annotations

import math
import struct
import wave
from pathlib import Path

SR = 44100


def write_wav(path: Path, samples: list[float]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    pcm = bytearray()
    for s in samples:
        v = max(-1.0, min(1.0, s))
        pcm.extend(struct.pack("<h", int(v * 32767.0)))
    with wave.open(str(path), "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(SR)
        wf.writeframes(bytes(pcm))


def make_energy_beat(
    duration_s: float = 10.0,
    bpm: float = 132.0,
    sub_hz: float = 55.0,
    wobble_hz: float = 0.0,
) -> list[float]:
    """Original driving electronic / workout / bass loop."""
    n = int(SR * duration_s)
    beat_len = 60.0 / bpm
    bass_notes = [sub_hz, sub_hz, sub_hz * 1.189, sub_hz * 1.335, sub_hz, sub_hz, sub_hz * 1.498, sub_hz * 1.335]
    arp_notes = [sub_hz * 4.0, sub_hz * 4.757, sub_hz * 5.993, sub_hz * 8.0]
    out: list[float] = []
    for i in range(n):
        t = i / SR
        beat_pos = (t % beat_len) / beat_len
        step = int(t / (beat_len / 2.0))
        bar_step = int(t / beat_len)

        kick_env = math.exp(-beat_pos * 14.0)
        kick_freq = 46.0 + 110.0 * math.exp(-beat_pos * 28.0)
        kick = math.sin(2.0 * math.pi * kick_freq * (t % beat_len)) * kick_env * 0.52

        bf = bass_notes[bar_step % len(bass_notes)]
        sub_pos = (t % (beat_len / 2.0)) / (beat_len / 2.0)
        bass_env = math.exp(-sub_pos * 3.8)
        wob = 0.5 + 0.5 * math.sin(2.0 * math.pi * wobble_hz * t) if wobble_hz > 0.0 else 1.0
        bass = (
            0.72 * math.sin(2.0 * math.pi * bf * t)
            + 0.28 * math.sin(4.0 * math.pi * bf * t)
        ) * bass_env * wob * 0.36

        af = arp_notes[step % len(arp_notes)]
        arp_env = math.exp(-sub_pos * 6.5)
        arp = (math.sin(2.0 * math.pi * af * t) + 0.25 * math.sin(6.0 * math.pi * af * t)) * arp_env * 0.14

        fade = min(1.0, t / 0.12, (duration_s - t) / 0.25)
        out.append((kick + bass + arp) * max(0.0, fade))
    return out


def make_retro_groove(duration_s: float = 10.0, bpm: float = 104.0, base_hz: float = 220.0) -> list[float]:
    """Warm nostalgic chord groove (80s/90s & 2000s vibe)."""
    n = int(SR * duration_s)
    beat_len = 60.0 / bpm
    chords = [
        (base_hz, base_hz * 1.189, base_hz * 1.498),
        (base_hz * 0.794, base_hz, base_hz * 1.189),
        (base_hz * 0.891, base_hz * 1.122, base_hz * 1.335),
        (base_hz * 0.749, base_hz * 0.891, base_hz * 1.122),
    ]
    out: list[float] = []
    for i in range(n):
        t = i / SR
        c = chords[int(t / (beat_len * 4.0)) % len(chords)]
        pad = sum(math.sin(2.0 * math.pi * f * t) for f in c) * 0.11
        pulse = 0.65 + 0.35 * math.sin(2.0 * math.pi * (t / beat_len))
        bass = math.sin(2.0 * math.pi * (c[0] * 0.5) * t) * 0.27 * pulse
        beat_pos = (t % beat_len) / beat_len
        kick = math.sin(2.0 * math.pi * (50.0 + 78.0 * math.exp(-beat_pos * 24.0)) * (t % beat_len)) * math.exp(-beat_pos * 15.0) * 0.30
        fade = min(1.0, t / 0.2, (duration_s - t) / 0.35)
        out.append((pad + bass + kick) * max(0.0, fade))
    return out


def make_warm_acoustic(duration_s: float = 10.0, bpm: float = 96.0) -> list[float]:
    """Sunny acoustic guitar-like plucked chords for Brasilidades FM demo."""
    n = int(SR * duration_s)
    beat_len = 60.0 / bpm
    chords = [
        (196.00, 246.94, 293.66, 369.99),  # Gmaj7
        (164.81, 196.00, 246.94, 293.66),  # Em7
        (220.00, 261.63, 329.63, 392.00),  # Am7
        (146.83, 220.00, 261.63, 369.99),  # D7
    ]
    out: list[float] = []
    for i in range(n):
        t = i / SR
        c = chords[int(t / (beat_len * 4.0)) % len(chords)]
        sub = t % (beat_len * 0.5)
        pluck = math.exp(-sub * 5.2)
        guitar = sum(
            (0.75 * math.sin(2.0 * math.pi * f * t) + 0.25 * math.sin(4.0 * math.pi * f * t))
            for f in c
        ) * 0.08 * pluck
        surdo_pos = (t % beat_len) / beat_len
        surdo = math.sin(2.0 * math.pi * 68.0 * (t % beat_len)) * math.exp(-surdo_pos * 9.0) * 0.28
        fade = min(1.0, t / 0.2, (duration_s - t) / 0.35)
        out.append((guitar + surdo) * max(0.0, fade))
    return out


def make_podcast_jingle(duration_s: float = 10.0, base_hz: float = 246.94) -> list[float]:
    """Clean studio intro chime + gentle ambient bed for podcast/talk slots."""
    n = int(SR * duration_s)
    notes = [base_hz, base_hz * 1.25, base_hz * 1.5, base_hz * 2.0]
    out: list[float] = []
    for i in range(n):
        t = i / SR
        chime = 0.0
        for idx, freq in enumerate(notes):
            dt = t - idx * 0.28
            if dt >= 0.0:
                chime += math.sin(2.0 * math.pi * freq * dt) * math.exp(-dt * 2.8) * 0.22
        bed = (
            math.sin(2.0 * math.pi * (base_hz * 0.5) * t) * 0.09
            + math.sin(2.0 * math.pi * (base_hz * 0.75) * t) * 0.06
        ) * (0.7 + 0.3 * math.sin(0.8 * t))
        fade = min(1.0, t / 0.08, (duration_s - t) / 0.45)
        out.append((chime + bed) * max(0.0, fade))
    return out


def setup_starter_stations(root: Path) -> None:
    stations = [
        (
            "01_CDR_2000",
            """# CD-R 2000 — Coloque seus MP3/FLAC/WAV/OGG/M4A dos anos 2000 aqui!
name = CD-R 2000
subtitle = Pop, Nu-Metal & R&B 2000–2009
badge = ANOS 2000
category = Décadas
mode = radio
accent = #94a3b8
shuffle = true
vinheta_every = 3
""",
            "01_Lan_House_Nostalgia.wav",
            make_retro_groove(10.0, 114.0, 246.94),
            None,
        ),
        (
            "02_Rewind_80_90",
            """# Rewind 80/90 — Flashback 80s & 90s (jogue seus clássicos aqui!)
name = Rewind 80/90
subtitle = Fita K7 • Flashback 80s & 90s
badge = DÉCADAS
category = Décadas
mode = radio
accent = #c27832
shuffle = true
vinheta_every = 3
""",
            "01_Fita_K7_Lado_A.wav",
            make_retro_groove(10.0, 102.0, 220.0),
            None,
        ),
        (
            "03_SubZero_140",
            """# SubZero 140 — Dubstep, Riddim & Grave Pesado
name = SubZero 140
subtitle = Dubstep, Riddim & Grave Pesado
badge = DUBSTEP
category = Eletrônica & Bass
mode = radio
accent = #71717a
shuffle = true
vinheta_every = 4
""",
            "01_Sub_Pressure_140BPM.wav",
            make_energy_beat(10.0, 140.0, 49.0, 4.66),
            None,
        ),
        (
            "04_Afterhours",
            """# Afterhours — House, Techno & Festival EDM
name = Afterhours
subtitle = House, Techno & Festival EDM
badge = ELETRÔNICA
category = Eletrônica & Bass
mode = radio
accent = #a1a1aa
shuffle = true
vinheta_every = 4
""",
            "01_Club_Groove_126BPM.wav",
            make_energy_beat(10.0, 126.0, 58.27, 0.0),
            None,
        ),
        (
            "05_Brasilidades_FM",
            """# Brasilidades FM — MPB, Rock Nacional & Pagode 90
name = Brasilidades FM
subtitle = MPB, Rock Nacional & Pagode 90
badge = MÚSICA BR
category = Brasil
mode = radio
accent = #d4a73a
shuffle = true
vinheta_every = 3
""",
            "01_O_Som_do_Churrasco.wav",
            make_warm_acoustic(10.0, 96.0),
            None,
        ),
        (
            "06_Baile_da_Rua",
            """# Baile da Rua — Funk, Trap BR & Paredão
name = Baile da Rua
subtitle = Funk, Trap BR & Paredão
badge = FUNK & TRAP
category = Brasil
mode = radio
accent = #c94d14
shuffle = true
vinheta_every = 3
""",
            "01_Paredao_Beat_130BPM.wav",
            make_energy_beat(10.0, 130.0, 51.91, 2.16),
            None,
        ),
        (
            "07_Modo_Foco",
            """# Modo Foco — Academia, BPM Alto & Hype (coloque vinhetas de voz em vinhetas/)
name = Modo Foco
subtitle = Academia • BPM Alto & Hype
badge = TREINO
category = Treino & Podcasts
mode = radio
accent = #d4a828
shuffle = true
vinheta_every = 2
""",
            "01_Pump_Session_136BPM.wav",
            make_energy_beat(10.0, 136.0, 55.0, 0.0),
            ("vinhetas", "01_Vinheta_Modo_Foco.wav", make_podcast_jingle(4.0, 329.63)),
        ),
        (
            "08_Estudio_Talk",
            """# Estúdio Talk — Episódios Longos & Novidades (salva o segundo exato onde você parou)
name = Estúdio Talk
subtitle = Episódios Longos & Novidades
badge = PODCAST
category = Treino & Podcasts
mode = podcast
accent = #c69668
shuffle = false
""",
            "01_Vinheta_Estudio_Talk.wav",
            make_podcast_jingle(10.0, 246.94),
            None,
        ),
        (
            "09_Balada_VIP",
            """# Balada & Club — Músicas específicas para tocar automaticamente em 3D nas baladas do jogo!
# Dica: dentro de qualquer balada/bar no GTA VI, aperte F9 para marcar o palco/pista como Balada.
name = Balada & Club
subtitle = Pista VIP • Som Ambiente 3D
badge = BALADA
category = Eletrônica & Bass
mode = radio
club = true
accent = #e4e4e7
shuffle = true
vinheta_every = 4
""",
            "01_Vice_Nightclub_128BPM.wav",
            make_energy_beat(10.0, 128.0, 51.91, 0.0),
            None,
        ),
    ]

    for folder, ini_text, demo_name, samples, vinheta in stations:
        st_dir = root / folder
        st_dir.mkdir(parents=True, exist_ok=True)
        ini_path = st_dir / "station.ini"
        if not ini_path.exists():
            ini_path.write_text(ini_text, encoding="utf-8")
        demo_path = st_dir / demo_name
        if not demo_path.exists():
            write_wav(demo_path, samples)
        if vinheta is not None:
            vsub, vname, vsamples = vinheta
            vpath = st_dir / vsub / vname
            if not vpath.exists():
                write_wav(vpath, vsamples)
    print(f"Starter stations ready in: {root}")


if __name__ == "__main__":
    import sys

    target = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parent.parent / "stations"
    setup_starter_stations(target)
