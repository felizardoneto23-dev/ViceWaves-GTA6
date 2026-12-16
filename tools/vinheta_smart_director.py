"""ViceWaves — Gerador das 20 Reações Curtas do Diretor de Rádio Inteligente (4s–8s).

Gera falas rápidas e conversacionais em `_smart/vinhetas/` para cada ambiente/evento:
- `raro_` (3x): Carro Raro -> Velozes & Furiosos / Corrida
- `fuga_` (3x): Fuga Policial 2+ estrelas -> Trilha de ação
- `escapou_` (2x): Despistou a polícia -> Comemoração no próximo intervalo
- `caixinha_` (4x): Caixinha de som 3D -> Rolê na rua / churrasco
- `fone_` (4x): Fones a pé -> Cidade no ouvido
- `salto_` (2x): Salto de rampa longo -> Sem cortar música
- `batida_` (2x): Batida forte -> Zoeira curta sem cortar música
"""

from __future__ import annotations

import argparse
import dataclasses
import json
import sys
import tempfile
from pathlib import Path

import numpy as np

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

from vinheta_formatos import (  # noqa: E402
    _synth_camera_flash,
    _synth_engine_rev,
    _synth_tire_screech,
    _synth_walkie_beep,
)
from vinheta_louca import (  # noqa: E402
    STATIONS_ROOT,
    CrazySpotSpec,
    VoiceCue,
    _apply_hook_doubler,
    _apply_stutter_chop,
    _apply_tail_pingpong_echo,
    _pan_stereo,
    _synth_airhorn,
    _synth_bluetooth_chime,
    _synth_laser_zap,
    _synth_record_scratch,
    _synth_siren_whoop,
)
from vinheta_louca_vol3 import (  # noqa: E402
    PERSONA_LABELS,
    _synth_car_horn,
    _synth_crowd_cheer,
    _synth_rimshot,
    _synth_sad_trombone,
    _synth_vol3_persona_clip,
    _synth_whip_crack,
)
from vinheta_studio import (  # noqa: E402
    SR,
    _encode_mix_to_mp3,
    _env_fade,
    _place,
    _sidechain_duck_envelope,
    _stereo_plate_reverb,
    _synth_chime,
    _synth_drum_groove,
    _synth_sub_drop,
    _write_wav_float32,
    find_ffmpeg_pair,
)

SMART_DIR = STATIONS_ROOT / "_smart"
SMART_VINHETAS_DIR = SMART_DIR / "vinhetas"
DEFAULT_MANIFEST = Path(
    r"C:\Users\feliz\.gemini\antigravity\brain\5165304c-5537-462a-b344-b9d2b4429caf\scratch\smart_manifest.json"
)


def _build_short_sfx_bed(kind: str, total_s: float, cue_spans: list[tuple[float, float]]) -> np.ndarray:
    total_n = int(total_s * SR)
    bed = np.zeros((total_n, 2), dtype=np.float32)
    t_end = cue_spans[-1][1] if cue_spans else max(0.0, total_s - 1.0)
    t_mid = cue_spans[1][0] - 0.08 if len(cue_spans) > 1 else max(0.0, total_s * 0.45)

    if kind == "smart_race":
        _place(bed, _synth_engine_rev(0.95, amp=0.38), 0.0)
        _place(bed, _synth_sub_drop(0.90, 98.0, 34.0, amp=0.44), max(0.0, t_mid))
        bed += _synth_drum_groove(total_s, 0.25, bpm=134.0, style="club", amp=0.22)
        _place(bed, _synth_laser_zap(0.28, amp=0.32), max(0.0, t_end - 0.12))
    elif kind == "smart_chase":
        _place(bed, _synth_walkie_beep(amp=0.36), 0.02)
        _place(bed, _synth_siren_whoop(0.50, amp=0.28), 0.14)
        _place(bed, _synth_tire_screech(0.55, amp=0.30), max(0.0, t_mid - 0.15))
        bed += _synth_drum_groove(total_s, 0.25, bpm=138.0, style="baile", amp=0.22)
    elif kind == "smart_escaped":
        _place(bed, _synth_chime(0.04, total_n, [523.25, 659.25, 783.99], amp=0.20), 0.0)
        _place(bed, _synth_crowd_cheer(1.4, amp=0.24), max(0.0, t_mid))
    elif kind == "smart_speaker":
        _place(bed, _synth_bluetooth_chime(amp=0.34), 0.0)
        _place(bed, _synth_airhorn((0.12, 0.22), gap_s=0.06, amp=0.28), max(0.0, t_mid - 0.25))
        bed += _synth_drum_groove(total_s, 0.35, bpm=122.0, style="fm_rock", amp=0.20)
    elif kind == "smart_headphones":
        _place(bed, _synth_chime(0.04, total_n, [440.0, 554.37, 659.25], amp=0.18), 0.0)
        _place(bed, _synth_record_scratch(0.26, amp=0.32), max(0.0, t_mid - 0.05))
    elif kind == "smart_jump":
        _place(bed, _synth_camera_flash(amp=0.36), 0.0)
        _place(bed, _synth_whip_crack(amp=0.36), max(0.0, t_end - 0.15))
    elif kind == "smart_crash":
        _place(bed, _synth_tire_screech(0.45, amp=0.36), 0.0)
        _place(bed, _synth_car_horn(amp=0.32), 0.22)
        _place(bed, _synth_sad_trombone(amp=0.28), max(0.0, t_end - 0.25))
        _place(bed, _synth_rimshot(amp=0.32), max(0.0, t_end - 0.10))

    return np.clip(bed, -0.95, 0.95).astype(np.float32)


def render_smart_spot(ffmpeg_exe: str, spec: CrazySpotSpec, out_dir: Path) -> Path:
    out_dir.mkdir(parents=True, exist_ok=True)
    dest = out_dir / spec.filename
    with tempfile.TemporaryDirectory(prefix="vw_smart_") as td:
        tdir = Path(td)
        clips: list[np.ndarray] = []
        for idx, cue in enumerate(spec.cues):
            clip = _synth_vol3_persona_clip(ffmpeg_exe, cue.text, cue.persona, tdir, f"cue{idx}")
            if cue.stutter:
                clip = _apply_stutter_chop(clip, chop_ms=105.0, repeats=2)
            if abs(cue.pan) > 0.01:
                clip = _pan_stereo(clip, cue.pan)
            if cue.hook_fx:
                clip = _apply_hook_doubler(clip, tail_s=0.85, mix=0.28)
                clip, _ = _apply_tail_pingpong_echo(clip, delay_ms=210.0, echo_mix=0.75)
            clips.append(clip)

        cursor_s = 0.0
        cue_spans: list[tuple[float, float]] = []
        for cue, clip in zip(spec.cues, clips):
            start_s = max(0.0, cursor_s + cue.gap_after_prev_s)
            end_s = start_s + len(clip) / SR
            cue_spans.append((start_s, end_s))
            cursor_s = end_s

        total_s = cursor_s + 0.90
        total_n = int(total_s * SR)

        bed = _build_short_sfx_bed(spec.bed_builder, total_s, cue_spans)[:total_n]
        voice_dry = np.zeros((total_n, 2), dtype=np.float32)
        for clip, (start_s, _) in zip(clips, cue_spans):
            _place(voice_dry, clip, start_s)

        voice_wet = _stereo_plate_reverb(voice_dry, wet=0.18, predelay_ms=18.0)[:total_n]
        duck = _sidechain_duck_envelope(voice_wet, duck_floor=0.40)
        bed *= duck[:, None]
        bed *= _env_fade(total_n, attack_s=0.015, release_s=0.45)[:, None]

        v_peak = float(np.max(np.abs(voice_wet))) + 1e-6
        voice_norm = voice_wet / v_peak * 0.86
        mixed = np.tanh((voice_norm + bed * 0.85) * 0.94).astype(np.float32)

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
class SmartSpotEntry:
    category: str
    spot: CrazySpotSpec


SMART_SPOTS: list[SmartSpotEntry] = [
    # Carro Raro (3)
    SmartSpotEntry(
        "Carro Raro",
        CrazySpotSpec(
            filename="raro_nave_velozes.mp3",
            title="Nave de Corrida - Rádio Inteligente",
            artist="ViceWaves DJ",
            bed_builder="smart_race",
            cues=[
                VoiceCue("Opa, olha a nave que você acabou de pegar!", "hype_dj", 0.35),
                VoiceCue("Deixa comigo que esse motor pede trilha de corrida!", "deboche_f", 0.16, pan=0.25, hook_fx=True),
            ],
        ),
    ),
    SmartSpotEntry(
        "Carro Raro",
        CrazySpotSpec(
            filename="raro_motor_roncando.mp3",
            title="Supercarro na Pista - Rádio Inteligente",
            artist="ViceWaves DJ",
            bed_builder="smart_race",
            cues=[
                VoiceCue("Atenção asfalto de Vice City... máquina pesada detectada!", "trailer_deus", 0.32),
                VoiceCue("Pisa fundo que hoje o som é puro Velozes e Furiosos!", "hype_dj", 0.16, hook_fx=True),
            ],
        ),
    ),
    SmartSpotEntry(
        "Carro Raro",
        CrazySpotSpec(
            filename="raro_turbo_ativado.mp3",
            title="Turbo no Painel - Rádio Inteligente",
            artist="ViceWaves DJ",
            bed_builder="smart_race",
            cues=[
                VoiceCue("Com um carro raro desses não dá pra ir devagar, né?", "deboche_f", 0.32, pan=-0.20),
                VoiceCue("Segura esse drop e acelera!", "hype_dj", 0.18, hook_fx=True),
            ],
        ),
    ),
    # Fuga Policial (3)
    SmartSpotEntry(
        "Fuga Policial",
        CrazySpotSpec(
            filename="fuga_estrelas_no_retrovisor.mp3",
            title="Estrelas no Retrovisor - Rádio Inteligente",
            artist="ViceWaves DJ",
            bed_builder="smart_chase",
            cues=[
                VoiceCue("Sirene no retrovisor! Segura o volante que começou a trilha da fuga!", "reporter_heli", 0.36, hook_fx=True),
            ],
        ),
    ),
    SmartSpotEntry(
        "Fuga Policial",
        CrazySpotSpec(
            filename="fuga_cercado_acelera.mp3",
            title="Perseguição ao Vivo - Rádio Inteligente",
            artist="ViceWaves DJ",
            bed_builder="smart_chase",
            cues=[
                VoiceCue("Atenção piloto! Viatura na cola!", "robo_aviso", 0.32),
                VoiceCue("Aumenta o grave e mostra quem manda nessa cidade!", "hype_dj", 0.16, hook_fx=True),
            ],
        ),
    ),
    SmartSpotEntry(
        "Fuga Policial",
        CrazySpotSpec(
            filename="fuga_aguia_no_ceu.mp3",
            title="Modo Fuga Ativado - Rádio Inteligente",
            artist="ViceWaves DJ",
            bed_builder="smart_chase",
            cues=[
                VoiceCue("Não olha pra trás agora... só pisa e segue a batida da fuga!", "hype_dj", 0.36, hook_fx=True),
            ],
        ),
    ),
    # Pós-Fuga (2)
    SmartSpotEntry(
        "Pós-Fuga",
        CrazySpotSpec(
            filename="escapou_despistou_geral.mp3",
            title="Despistou Geral - Rádio Inteligente",
            artist="ViceWaves DJ",
            bed_builder="smart_escaped",
            cues=[
                VoiceCue("Despistou geral! Radar limpo... agora respira que o som volta ao normal.", "deboche_f", 0.32, hook_fx=True),
            ],
        ),
    ),
    SmartSpotEntry(
        "Pós-Fuga",
        CrazySpotSpec(
            filename="escapou_alivio_piloto.mp3",
            title="Fuga Concluída - Rádio Inteligente",
            artist="ViceWaves DJ",
            bed_builder="smart_escaped",
            cues=[
                VoiceCue("Essa foi por pouco, piloto! Polícia pra trás, programação normal de volta!", "hype_dj", 0.32, hook_fx=True),
            ],
        ),
    ),
    # Caixinha 3D (4)
    SmartSpotEntry(
        "Caixinha 3D",
        CrazySpotSpec(
            filename="caixinha_churrasco_rolando.mp3",
            title="Caixinha Animada - ViceWaves",
            artist="ViceWaves DJ",
            bed_builder="smart_speaker",
            cues=[
                VoiceCue("E aí galera na caixinha de som! Aumenta esse volume que a ViceWaves tá mandando no rolê!", "hype_dj", 0.34, hook_fx=True),
            ],
        ),
    ),
    SmartSpotEntry(
        "Caixinha 3D",
        CrazySpotSpec(
            filename="caixinha_som_na_rua.mp3",
            title="Som na Calçada - ViceWaves",
            artist="ViceWaves DJ",
            bed_builder="smart_speaker",
            cues=[
                VoiceCue("Caixinha ligada na rua!", "deboche_f", 0.30, pan=-0.20),
                VoiceCue("Se o vizinho reclamar, chama ele pra curtir também!", "hype_dj", 0.16, pan=0.20, hook_fx=True),
            ],
        ),
    ),
    SmartSpotEntry(
        "Caixinha 3D",
        CrazySpotSpec(
            filename="caixinha_roda_de_amigos.mp3",
            title="Roda de Amigos - ViceWaves",
            artist="ViceWaves DJ",
            bed_builder="smart_speaker",
            cues=[
                VoiceCue("Som na caixinha batendo liso! Aproveita a vibe com a galera na área!", "hype_dj", 0.34, hook_fx=True),
            ],
        ),
    ),
    SmartSpotEntry(
        "Caixinha 3D",
        CrazySpotSpec(
            filename="caixinha_bateria_cheia.mp3",
            title="Caixa Portátil Conectada - ViceWaves",
            artist="ViceWaves DJ",
            bed_builder="smart_speaker",
            cues=[
                VoiceCue("Caixa portátil conectada com energia máxima.", "robo_aviso", 0.32),
                VoiceCue("Bora animar esse pedaço de Vice City!", "deboche_f", 0.16, hook_fx=True),
            ],
        ),
    ),
    # Fones de Ouvido (4)
    SmartSpotEntry(
        "Fones de Ouvido",
        CrazySpotSpec(
            filename="fone_caminhando_cidade.mp3",
            title="Trilha nos Fones - ViceWaves",
            artist="ViceWaves DJ",
            bed_builder="smart_headphones",
            cues=[
                VoiceCue("Você nos fones, caminhando por Vice City... deixa a batida guiar o seu rolê.", "calma_fake", 0.30, hook_fx=True),
            ],
        ),
    ),
    SmartSpotEntry(
        "Fones de Ouvido",
        CrazySpotSpec(
            filename="fone_modo_protagonista.mp3",
            title="Modo Protagonista - ViceWaves",
            artist="ViceWaves DJ",
            bed_builder="smart_headphones",
            cues=[
                VoiceCue("De fone andando na calçada com esse som... parece até cena de filme, hein!", "deboche_f", 0.30, hook_fx=True),
            ],
        ),
    ),
    SmartSpotEntry(
        "Fones de Ouvido",
        CrazySpotSpec(
            filename="fone_no_ouvido_firme.mp3",
            title="A Pé Conectado - ViceWaves",
            artist="ViceWaves DJ",
            bed_builder="smart_headphones",
            cues=[
                VoiceCue("A pé mas conectado! ViceWaves direto no seu ouvido sem perder o ritmo!", "hype_dj", 0.30, hook_fx=True),
            ],
        ),
    ),
    SmartSpotEntry(
        "Fones de Ouvido",
        CrazySpotSpec(
            filename="fone_olho_na_rua.mp3",
            title="Atenção na Faixa - ViceWaves",
            artist="ViceWaves DJ",
            bed_builder="smart_headphones",
            cues=[
                VoiceCue("Modo fone ligado! Só olha pros dois lados antes de atravessar a rua, beleza?", "deboche_f", 0.30, hook_fx=True),
            ],
        ),
    ),
    # Salto de Rampa (2)
    SmartSpotEntry(
        "Salto de Rampa",
        CrazySpotSpec(
            filename="salto_voando_alto.mp3",
            title="Decolagem na Rampa - Rádio Inteligente",
            artist="ViceWaves DJ",
            bed_builder="smart_jump",
            cues=[
                VoiceCue("QUE SALTO FOI ESSE?! Decolou na rampa sem asa nenhuma e ainda caiu inteiro — parabéns pra suspensão!", "narrador_futebol", 0.32, hook_fx=True),
            ],
        ),
    ),
    SmartSpotEntry(
        "Salto de Rampa",
        CrazySpotSpec(
            filename="salto_gravidade_zero.mp3",
            title="Gravidade Zero - Rádio Inteligente",
            artist="ViceWaves DJ",
            bed_builder="smart_jump",
            cues=[
                VoiceCue("UIA! Voou bonito demais nessa rampa, hein?! Aterrissou na moral e seguiu o baile!", "esquilo_turbo", 0.28, hook_fx=True),
            ],
        ),
    ),
    # Batida Forte (2)
    SmartSpotEntry(
        "Batida Forte",
        CrazySpotSpec(
            filename="batida_parachoque_seguro.mp3",
            title="Seguro do Carro - Rádio Inteligente",
            artist="ViceWaves DJ",
            bed_builder="smart_crash",
            cues=[
                VoiceCue("Eita! O seguro cobre esse para-choque ou vai fingir que já comprou amassado?", "deboche_f", 0.36, hook_fx=True),
            ],
        ),
    ),
    SmartSpotEntry(
        "Batida Forte",
        CrazySpotSpec(
            filename="batida_barbeiro_aovivo.mp3",
            title="Barbeiro ao Vivo - Rádio Inteligente",
            artist="ViceWaves DJ",
            bed_builder="smart_crash",
            cues=[
                VoiceCue("OPA! Alguém tirou a carteira de motorista dentro do pacote de salgadinho!", "esquilo_turbo", 0.36, hook_fx=True),
            ],
        ),
    ),
]


def ensure_smart_folders() -> None:
    for sub in ("corrida", "fuga", "vinhetas"):
        (SMART_DIR / sub).mkdir(parents=True, exist_ok=True)
    readme = SMART_DIR / "LEIA-ME.txt"
    readme.write_text(
        "ViceWaves - Radio Inteligente (_smart)\n"
        "=====================================\n\n"
        "- corrida\\  : Coloque aqui MP3s extras de Velozes e Furiosos / corrida para quando pegar carro raro.\n"
        "              (O sistema tambem puxa automaticamente faixas como Tokyo Drift / Six Days das suas estacoes!)\n"
        "- fuga\\     : Coloque aqui MP3s extras de acao/perseguicao para fugas de 2+ estrelas.\n"
        "- vinhetas\\ : Reacoes curtas do DJ por contexto (raro_, fuga_, escapou_, caixinha_, fone_, salto_, batida_).\n"
        "- smart_radio.json : Configura modelos raros salvos [R], queries de faixas e cooldowns.\n",
        encoding="utf-8",
    )


def main() -> int:
    parser = argparse.ArgumentParser(description="Gera as 20 vinhetas curtas do Diretor de Rádio Inteligente.")
    parser.add_argument("--only", default="", help="Filtra por substring")
    parser.add_argument("--force", action="store_true", help="Regenera mesmo se já existir")
    args = parser.parse_args()

    ensure_smart_folders()
    ffmpeg_exe, _ = find_ffmpeg_pair()
    targets = SMART_SPOTS
    if args.only:
        needle = args.only.lower()
        targets = [
            s
            for s in SMART_SPOTS
            if needle in s.spot.filename.lower()
            or needle in s.category.lower()
            or needle in s.spot.title.lower()
        ]
        print(f"Filtro --only={args.only!r}: {len(targets)} de {len(SMART_SPOTS)}.")

    manifest_rows = []
    ok = 0
    skipped = 0
    for idx, entry in enumerate(targets, 1):
        dest = SMART_VINHETAS_DIR / entry.spot.filename
        if dest.is_file() and dest.stat().st_size > 20_000 and not args.force:
            print(f"[{idx}/{len(targets)}] SKIP: {entry.spot.filename}", flush=True)
            skipped += 1
        else:
            render_smart_spot(ffmpeg_exe, entry.spot, SMART_VINHETAS_DIR)
            kb = dest.stat().st_size / 1024.0
            print(f"[{idx}/{len(targets)}] OK [{entry.category}]: {entry.spot.filename} ({kb:.1f} KB)", flush=True)
            ok += 1

        manifest_rows.append(
            {
                "category": entry.category,
                "filename": entry.spot.filename,
                "path": str(dest),
                "title": entry.spot.title,
                "bed_builder": entry.spot.bed_builder,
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

    DEFAULT_MANIFEST.parent.mkdir(parents=True, exist_ok=True)
    DEFAULT_MANIFEST.write_text(json.dumps(manifest_rows, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"\nResumo Smart Director: {ok} geradas, {skipped} mantidas, manifesto em {DEFAULT_MANIFEST}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
