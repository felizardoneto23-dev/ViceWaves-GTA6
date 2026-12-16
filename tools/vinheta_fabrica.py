"""Fabrica de vinhetas ViceWaves: efeitos de transicao sintetizados + voz neural PT-BR.

Efeitos calibrados por medicao de bancos de efeitos de transicao de referencia
(envelopes medidos em janelas de 250 ms; nenhum audio de referencia e usado):
  * whoosh : ataque 0,25 s, brilho 5,4 kHz caindo para ~2,5 kHz, cauda ~1,5 s
  * impact : estalo + boom com 85-90% da energia abaixo de 150 Hz, cauda ~2 s
  * riser  : ~2,3 s subindo de -40 para -16 dB e de 4,5 para 5,9 kHz, corte seco

Cada vinheta = lista de eventos (efeito ou fala) posicionados no tempo; a voz passa por
uma cadeia de radio FM no ffmpeg; a mistura sai normalizada em -14 LUFS / -1 dBTP.

Uso:
    python tools/vinheta_fabrica.py --estacao rewind --out OUVIR/03_Rewind.mp3
    python tools/vinheta_fabrica.py --lista
"""

from __future__ import annotations

import argparse
import asyncio
import subprocess
import tempfile
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable

import edge_tts
import numpy as np
from scipy import signal
from scipy.io import wavfile

SR = 48000
RNG = np.random.default_rng(20261215)


# ---------------------------------------------------------------- efeitos sintetizados
def _t(sec: float) -> np.ndarray:
    return np.arange(int(sec * SR)) / SR


def _bandpass_sweep(noise: np.ndarray, f0: float, f1: float, q: float = 2.0) -> np.ndarray:
    """Ruido por um passa-banda cuja frequencia central varre f0 -> f1 (blocos de 10 ms)."""
    out = np.zeros_like(noise)
    blk = int(0.01 * SR)
    n_blk = max(1, len(noise) // blk)
    zi = None
    for i in range(n_blk + 1):
        a, b = i * blk, min(len(noise), (i + 1) * blk)
        if a >= b:
            break
        frac = i / max(1, n_blk)
        fc = f0 * (f1 / f0) ** frac
        bw = fc / q
        lo, hi = max(20.0, fc - bw / 2), min(SR / 2 - 100, fc + bw / 2)
        bb, aa = signal.butter(2, [lo, hi], btype="band", fs=SR)
        if zi is None or len(zi) != max(len(aa), len(bb)) - 1:
            zi = signal.lfilter_zi(bb, aa) * 0
        out[a:b], zi = signal.lfilter(bb, aa, noise[a:b], zi=zi)
    return out


def whoosh(sec: float = 1.6, f_hi: float = 5400, f_lo: float = 2500) -> np.ndarray:
    t = _t(sec)
    env = np.minimum(1, t / 0.25) * np.exp(-np.maximum(0, t - 0.25) * 2.6)
    x = _bandpass_sweep(RNG.standard_normal(len(t)), f_hi, f_lo, q=1.6) * env
    return _norm(x, -12)


def reverse_whoosh(sec: float = 1.0) -> np.ndarray:
    return whoosh(sec, 2500, 6000)[::-1].copy()


def riser(sec: float = 2.3) -> np.ndarray:
    t = _t(sec)
    env = 10 ** ((-40 + 24 * (t / sec) ** 1.4) / 20)
    noise = _bandpass_sweep(RNG.standard_normal(len(t)), 1800, 6000, q=1.2)
    tone = np.sin(2 * np.pi * np.cumsum(300 + 1500 * (t / sec) ** 2) / SR) * 0.25
    x = (noise + tone) * env
    return _norm(x, -14)


def impact(sec: float = 2.2, boom_hz: float = 55) -> np.ndarray:
    t = _t(sec)
    click = RNG.standard_normal(len(t)) * np.exp(-t * 60)
    click = signal.lfilter(*signal.butter(2, 1500, "high", fs=SR), click)
    f = boom_hz + 70 * np.exp(-t * 18)
    boom = np.sin(2 * np.pi * np.cumsum(f) / SR) * np.exp(-t * 1.9)
    rumble = signal.lfilter(*signal.butter(2, 150, "low", fs=SR), RNG.standard_normal(len(t)))
    x = 0.35 * click + boom + 0.6 * rumble / (np.abs(rumble).max() + 1e-9) * np.exp(-t * 2.5)
    return _norm(x, -6)


def tape_rewind(sec: float = 1.3) -> np.ndarray:
    """Fita rebobinando: chiado + guincho que acelera."""
    t = _t(sec)
    speed = 1 + 6 * (t / sec) ** 1.5
    squeal = np.sin(2 * np.pi * np.cumsum(900 * speed) / SR) * 0.3
    warble = 1 + 0.4 * np.sin(2 * np.pi * np.cumsum(14 * speed) / SR)
    hiss = signal.lfilter(*signal.butter(2, 3000, "high", fs=SR), RNG.standard_normal(len(t))) * 0.5
    x = (squeal * warble + hiss) * np.minimum(1, t / 0.05) * np.minimum(1, (sec - t) / 0.03)
    return _norm(x, -14)


def play_click() -> np.ndarray:
    t = _t(0.12)
    x = RNG.standard_normal(len(t)) * np.exp(-t * 90) + np.sin(2 * np.pi * 180 * t) * np.exp(-t * 60)
    return _norm(x, -10)


def scratch(sec: float = 0.7) -> np.ndarray:
    """Scratch de DJ: ruido filtrado com tom indo e voltando rapido."""
    t = _t(sec)
    pos = np.abs(np.sin(2 * np.pi * 3.2 * t))
    x = _bandpass_sweep(RNG.standard_normal(len(t)), 600, 2400, q=3) * pos
    x += np.sin(2 * np.pi * np.cumsum(200 + 900 * pos) / SR) * 0.35 * pos
    return _norm(x, -12)


def modem_discado(sec: float = 1.5) -> np.ndarray:
    """Conexao discada estilizada: tons de discagem, apito e chiado de handshake."""
    t = _t(sec)
    x = np.zeros_like(t)
    # tom de discagem DTMF rapido (4 digitos)
    for k, (a, b) in enumerate([(697, 1209), (770, 1336), (852, 1477), (941, 1336)]):
        s, e = int(k * 0.09 * SR), int((k * 0.09 + 0.07) * SR)
        x[s:e] += 0.4 * (np.sin(2 * np.pi * a * t[s:e]) + np.sin(2 * np.pi * b * t[s:e]))
    s = int(0.4 * SR)
    seg = t[s:] - t[s]
    apito = np.sin(2 * np.pi * 2100 * seg) * (seg < 0.35)
    chiado = _bandpass_sweep(RNG.standard_normal(len(seg)), 1200, 3000, q=1.5) * (seg >= 0.35)
    warble = np.sin(2 * np.pi * np.cumsum(1800 + 600 * np.sign(np.sin(2 * np.pi * 9 * seg))) / SR) * (seg >= 0.35)
    x[s:] += 0.35 * apito + 0.5 * chiado / (np.abs(chiado).max() + 1e-9) + 0.25 * warble
    x *= np.minimum(1, (sec - t) / 0.05)
    return _norm(x, -14)


def telefone_toca(sec: float = 1.4) -> np.ndarray:
    """Toque de telefone antigo (campainha 2 batidas)."""
    t = _t(sec)
    trem = (np.sin(2 * np.pi * 20 * t) > 0).astype(float)
    tom = np.sin(2 * np.pi * 440 * t) + 0.6 * np.sin(2 * np.pi * 480 * t)
    gate = ((t % 0.7) < 0.45).astype(float)
    return _norm(tom * (0.6 + 0.4 * trem) * gate, -14)


def bip_bichinho(sec: float = 0.9) -> np.ndarray:
    """Bipes de bichinho virtual (onda quadrada aguda, 3 notas)."""
    t = _t(sec)
    x = np.zeros_like(t)
    for k, f in enumerate([2093, 2637, 3136]):
        s, e = int(k * 0.18 * SR), int((k * 0.18 + 0.12) * SR)
        x[s:e] = signal.square(2 * np.pi * f * t[s:e]) * 0.5
    return _norm(x, -16)


def synth_stab(freqs: list[float], sec: float = 1.2, decay: float = 2.5) -> np.ndarray:
    t = _t(sec)
    x = sum(signal.sawtooth(2 * np.pi * f * t) for f in freqs)
    x = signal.lfilter(*signal.butter(2, 3500, "low", fs=SR), x) * np.exp(-t * decay)
    return _norm(x, -12)


def batida(bpm: float, sec: float, padrao: str = "four") -> np.ndarray:
    """Bumbo + caixa/chimbal. 'four' = 4 no chao; 'funk' = tamborzao simplificado."""
    n = int(sec * SR)
    x = np.zeros(n)
    beat = 60.0 / bpm
    kt = _t(0.35)
    kick = np.sin(2 * np.pi * np.cumsum(50 + 110 * np.exp(-kt * 30)) / SR) * np.exp(-kt * 9)
    ht = _t(0.06)
    hat = signal.lfilter(*signal.butter(2, 7000, "high", fs=SR), RNG.standard_normal(len(ht))) * np.exp(-ht * 70) * 0.35
    st = _t(0.18)
    snare = (RNG.standard_normal(len(st)) * 0.6 + np.sin(2 * np.pi * 190 * st)) * np.exp(-st * 22) * 0.6
    if padrao == "four":
        hits = [(k * beat, kick) for k in range(int(sec / beat) + 1)]
        hits += [((k + 0.5) * beat, hat) for k in range(int(sec / beat) + 1)]
    else:  # funk: kick em 1, 1.75, 2.5 / caixa em 2 e 4 (por compasso de 4 tempos)
        bar = 4 * beat
        hits = []
        for b in range(int(sec / bar) + 1):
            o = b * bar
            hits += [(o + p * beat, kick) for p in (0, 0.75, 1.5, 2.5, 3.25)]
            hits += [(o + p * beat, snare) for p in (1, 3)]
            hits += [(o + p * beat * 0.5, hat) for p in range(8)]
    for pos, clip in hits:
        a = int(pos * SR)
        if a < n:
            seg = clip[: n - a]
            x[a: a + len(seg)] += seg
    return _norm(x, -16)


def wobble(bpm: float, sec: float, hz: float = 41.2) -> np.ndarray:
    """Baixo 'wobble' de dubstep: serra grave com filtro abrindo no ritmo."""
    t = _t(sec)
    saw = signal.sawtooth(2 * np.pi * hz * t) + signal.sawtooth(2 * np.pi * hz * 1.005 * t)
    lfo = 0.5 + 0.5 * np.sin(2 * np.pi * (bpm / 60.0) * 1.0 * t)
    out = np.zeros_like(saw)
    blk = int(0.005 * SR)
    for i in range(0, len(t), blk):
        fc = 120 + 1400 * lfo[i]
        bb, aa = signal.butter(2, fc, "low", fs=SR)
        out[i:i + blk] = signal.lfilter(bb, aa, saw[i:i + blk])
    out *= np.minimum(1, t / 0.05)
    return _norm(out, -14)


def _norm(x: np.ndarray, peak_db: float) -> np.ndarray:
    p = np.abs(x).max()
    return x if p == 0 else x / p * 10 ** (peak_db / 20)


# ---------------------------------------------------------------- voz
VOICE_CHAIN = ("highpass=f=95,equalizer=f=3000:t=q:w=1.1:g=4,"
               "acompressor=threshold=-19dB:ratio=5:attack=4:release=80:makeup=6")


@dataclass
class Fala:
    texto: str
    voz: str = "pt-BR-AntonioNeural"   # so usado no motor edge
    rate: str = "+6%"                   # so usado no motor edge
    extra: str = ""  # filtros ffmpeg extras depois da cadeia de radio (eco, reverb...)
    ganho_db: float = 0.0
    lingua: str = "pt"                  # pt, en, es... (Chatterbox Multilingual)
    animacao: float = 0.9               # exaggeration: 0.5 normal, 0.9+ locutor animado
    mulher: bool = False                # True = locutora (timbre da referencia feminina)


# Motor de voz: "chatterbox" (animado, GPU local) ou "edge" (neural online, mais calmo).
MOTOR = "chatterbox"
VENV_PY = Path(__file__).resolve().parent / ".venv" / "Scripts" / "python.exe"
_cache_chatterbox: dict[int, Path] = {}
# Voz de referencia para clonar (ex.: tools/minha_voz_ref.wav). None = voz padrao do modelo.
VOZ_REF: Path | None = None


REF_FEMININA = Path(__file__).resolve().parent / "ref_locutora.wav"


def referencia_feminina() -> Path:
    """Timbre feminino para o Chatterbox: uma fala animada de ~10 s gerada uma vez com voz
    neural feminina PT-BR. O Chatterbox copia o timbre; a animacao vem do exaggeration."""
    if REF_FEMININA.is_file():
        return REF_FEMININA
    mp3 = REF_FEMININA.with_suffix(".mp3")
    texto = ("Oi, gente! Que alegria ter vocês aqui comigo! Hoje a programação tá demais, "
             "só música boa, do jeitinho que vocês gostam. Aumenta o som e vem comigo!")
    asyncio.run(edge_tts.Communicate(texto, "pt-BR-FranciscaNeural", rate="+8%",
                                     pitch="+0Hz").save(str(mp3)))
    subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i", str(mp3),
                    "-ac", "1", "-ar", "24000", str(REF_FEMININA)], check=True)
    mp3.unlink(missing_ok=True)
    return REF_FEMININA


def pre_render_chatterbox(falas: list[tuple[int, Fala]], tmp: Path) -> None:
    """Gera todas as falas de uma vez (o modelo carrega uma vez so)."""
    import hashlib
    import json
    cache_dir = Path(__file__).resolve().parent / ".cache_vozes"
    cache_dir.mkdir(exist_ok=True)
    pedidos = []
    for i, f in falas:
        ref = str(VOZ_REF) if VOZ_REF else None
        if f.mulher:
            ref = str(referencia_feminina())
        chave = hashlib.sha1(json.dumps([f.texto, f.lingua, f.animacao, 0.3, ref],
                                        ensure_ascii=False).encode()).hexdigest()[:16]
        out = cache_dir / f"{chave}.wav"
        _cache_chatterbox[i] = out
        if out.is_file():  # mesma fala ja gerada: reaproveita
            continue
        pedidos.append({"texto": f.texto, "lingua": f.lingua, "out": str(out),
                        "animacao": f.animacao, "cfg": 0.3, "ref": ref})
    if not pedidos:
        return
    js = tmp / "pedidos.json"
    js.write_text(json.dumps(pedidos, ensure_ascii=False), encoding="utf-8")
    subprocess.run([str(VENV_PY), str(Path(__file__).resolve().parent / "voz_animada.py"), str(js)],
                   check=True)


def render_fala(f: Fala, tmp: Path, idx: int) -> np.ndarray:
    mp3 = tmp / f"f{idx}.mp3"
    wav = tmp / f"f{idx}.wav"
    if MOTOR == "chatterbox" and idx in _cache_chatterbox:
        mp3 = _cache_chatterbox[idx]
    else:
        asyncio.run(edge_tts.Communicate(f.texto, f.voz, rate=f.rate, pitch="+0Hz").save(str(mp3)))
    chain = VOICE_CHAIN + ("," + f.extra if f.extra else "")
    subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i", str(mp3),
                    "-af", chain, "-ac", "1", "-ar", str(SR), str(wav)], check=True)
    _, y = wavfile.read(wav)
    y = y.astype(np.float64) / 32768.0
    # tira silencio do comeco/fim para encaixe preciso
    idxs = np.where(np.abs(y) > 0.01)[0]
    if len(idxs):
        y = y[max(0, idxs[0] - 240): idxs[-1] + 2400]
    return y * 10 ** (f.ganho_db / 20)


# ---------------------------------------------------------------- musica de fundo
ESTACOES_DIR = Path(r"C:\Jogos_C\GTA_VI_Vodka\scripts\vicewaves_stations")
AUDIO_EXT = {".mp3", ".wav", ".ogg", ".flac", ".m4a"}
PASTAS_NAO_MUSICA = {"vinhetas", "dj", "intros", "jingles"}


def escolher_musica(pasta: str, semente: int) -> Path | None:
    raiz = ESTACOES_DIR / pasta
    faixas = sorted(p for p in raiz.rglob("*") if p.suffix.lower() in AUDIO_EXT
                    and not (set(q.name.lower() for q in p.parents) & PASTAS_NAO_MUSICA))
    if not faixas:
        return None
    return faixas[np.random.default_rng(semente).integers(len(faixas))]


def cama_musical(faixa: Path, dur: float) -> np.ndarray:
    """Trecho mais energetico da faixa (entre 20 s e 150 s), com a voz do cantor atenuada
    (cancelamento do centro L-R, graves do centro preservados) para nao brigar com o locutor."""
    proc = subprocess.run(
        ["ffmpeg", "-hide_banner", "-loglevel", "error", "-ss", "20", "-t", "130", "-i", str(faixa),
         "-ac", "2", "-ar", str(SR), "-f", "f32le", "-"], capture_output=True, check=True)
    st = np.frombuffer(proc.stdout, dtype=np.float32).reshape(-1, 2).astype(np.float64)
    n = int(dur * SR)
    if len(st) < n:
        st = np.pad(st, ((0, n - len(st)), (0, 0)))
    # Musica inteira (batida e grave ficam no centro; cancelar o centro esvaziava a cama).
    # Abre espaco para o locutor com um corte largo de ~5 dB na regiao da fala (1-4 kHz).
    cama = 0.5 * (st[:, 0] + st[:, 1])
    fala_banda = signal.lfilter(*signal.butter(2, [1000, 4000], "band", fs=SR), cama)
    cama = cama - 0.45 * fala_banda
    # janela de maior energia
    # energia em blocos de 0,5 s (reshape, O(N)) e janela deslizante por soma acumulada
    h = SR // 2
    nb = len(cama) // h
    rms = np.sqrt((cama[: nb * h].reshape(nb, h) ** 2).mean(axis=1)) if nb else np.zeros(1)
    jan = max(1, min(len(rms), int(dur * 2)))
    cs = np.concatenate([[0.0], np.cumsum(rms)])
    soma = cs[jan:] - cs[:-jan]
    ini = int(np.argmax(soma)) * h if len(soma) else 0
    trecho = cama[ini: ini + n]
    if len(trecho) < n:
        trecho = np.pad(trecho, (0, n - len(trecho)))
    t = np.arange(n) / SR
    trecho *= np.minimum(1, t / 0.4) * np.minimum(1, (dur - t) / 1.0)
    return _norm(trecho, -14)


def duck(cama: np.ndarray, voz: np.ndarray, fundo_db: float = -9.0, sob_voz_db: float = -19.0) -> np.ndarray:
    """Abaixa a musica quando o locutor fala (ataque 40 ms, retorno 350 ms)."""
    env = np.abs(voz)
    a_up, a_dn = np.exp(-1 / (0.04 * SR)), np.exp(-1 / (0.35 * SR))
    sm = np.zeros_like(env)
    acc = 0.0
    lvl = env.max() + 1e-9
    for i in range(0, len(env), 64):  # blocos de 64 amostras (rapido o bastante)
        x = env[i:i + 64].max() / lvl
        coef = a_up ** 64 if x > acc else a_dn ** 64
        acc = coef * acc + (1 - coef) * x
        sm[i:i + 64] = acc
    k = np.clip(sm / 0.15, 0, 1)
    g_db = fundo_db + (sob_voz_db - fundo_db) * k
    return cama * 10 ** (g_db / 20)


# ---------------------------------------------------------------- montagem
@dataclass
class Vinheta:
    titulo: str
    # Cada evento: (instante_s ou "apos:<i>+<s>", gerador) -- gerador devolve audio mono
    eventos: list[tuple[str, Callable[[Path, int], np.ndarray]]] = field(default_factory=list)
    cauda_s: float = 0.9
    pasta_musica: str | None = None   # pasta da estacao de onde sai a musica de fundo
    semente_musica: int = 1


def S(fn: Callable[[], np.ndarray]) -> Callable[[Path, int], np.ndarray]:
    return lambda _tmp, _i: fn()


class V:
    """Evento de fala (guarda a Fala para o pre-render em lote do Chatterbox)."""

    def __init__(self, f: Fala) -> None:
        self.fala = f

    def __call__(self, tmp: Path, i: int) -> np.ndarray:
        return render_fala(self.fala, tmp, i)


RISADAS_DIR = Path(__file__).resolve().parent / "risadas_prontas"


class L:
    """Evento de risada real (clipe do Chatterbox Turbo com timbre casado ao locutor).
    Conta como voz para abaixar a musica de fundo."""

    def __init__(self, nome: str, ganho_db: float = 0.0) -> None:
        self.nome, self.ganho_db = nome, ganho_db

    def __call__(self, tmp: Path, i: int) -> np.ndarray:
        wav = tmp / f"risada{i}.wav"
        subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i",
                        str(RISADAS_DIR / f"{self.nome}.wav"),
                        "-af", "highpass=f=90,acompressor=threshold=-20dB:ratio=3:attack=4:release=80:makeup=4",
                        "-ac", "1", "-ar", str(SR), str(wav)], check=True)
        _, y = wavfile.read(wav)
        y = y.astype(np.float64) / 32768.0
        idx = np.where(np.abs(y) > 0.01)[0]
        if len(idx):
            y = y[max(0, idx[0] - 240): idx[-1] + 2400]
        return _norm(y, -4.0 + self.ganho_db)


def montar(v: Vinheta, out: Path) -> None:
    with tempfile.TemporaryDirectory(prefix="vw_fab_") as td:
        tmp = Path(td)
        _cache_chatterbox.clear()
        if MOTOR == "chatterbox":
            pre_render_chatterbox(
                [(i, g.fala) for i, (_, g) in enumerate(v.eventos) if isinstance(g, V)], tmp)
        clips: list[np.ndarray] = []
        starts: list[float] = []
        for i, (quando, gen) in enumerate(v.eventos):
            clip = gen(tmp, i)
            if quando.startswith("fim:"):          # fim:<i>+<seg> = fim do evento i + seg
                ref, off = quando[4:].split("+") if "+" in quando[4:] else (quando[4:], "0")
                if "-" in ref:
                    ref, neg = ref.split("-")
                    off = str(-float(neg))
                r = int(ref)
                t0 = starts[r] + len(clips[r]) / SR + float(off)
            elif quando.startswith("ini:"):        # ini:<i>+<seg> = inicio do evento i + seg
                body = quando[4:]
                sign = 1.0
                if "-" in body:
                    ref, off = body.split("-")
                    sign = -1.0
                else:
                    ref, off = (body.split("+") + ["0"])[:2]
                t0 = starts[int(ref)] + sign * float(off)
            elif quando.startswith("antes:"):      # antes:<i> = termina exatamente no inicio de i
                # resolvido numa segunda passada
                t0 = float("nan")
            else:
                t0 = float(quando)
            clips.append(clip)
            starts.append(t0)
        # segunda passada: 'antes:<i>' (riser que termina no impacto)
        for i, (quando, _) in enumerate(v.eventos):
            if quando.startswith("antes:"):
                j = int(quando[6:])
                starts[i] = starts[j] - len(clips[i]) / SR
        shift = -min(0.0, min(starts))
        total = max(s + shift + len(c) / SR for s, c in zip(starts, clips)) + v.cauda_s
        mix = np.zeros(int(total * SR) + 1)
        vozes = np.zeros_like(mix)
        for (s, c), (_, g) in zip(zip(starts, clips), v.eventos):
            a = int((s + shift) * SR)
            mix[a: a + len(c)] += c[: len(mix) - a]
            if isinstance(g, (V, L)):
                vozes[a: a + len(c)] += c[: len(mix) - a]
        if v.pasta_musica:
            faixa = escolher_musica(v.pasta_musica, v.semente_musica)
            if faixa is not None:
                print(f"[fundo] {faixa.name}", flush=True)
                cama = cama_musical(faixa, len(mix) / SR)[: len(mix)]
                # cama com pico em 0 dB; entre falas fica em 0 dB, sob a voz desce para -10 dB
                mix += duck(cama / 10 ** (-14 / 20), vozes, fundo_db=0.0, sob_voz_db=-10.0)
        raw = tmp / "mix.wav"
        wavfile.write(raw, SR, (np.clip(mix, -1, 1) * 32767).astype(np.int16))
        out.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run([
            "ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i", str(raw),
            "-af", ("aformat=channel_layouts=stereo,extrastereo=m=1.0,"
                    "alimiter=limit=0.89:attack=3:release=60,"
                    f"loudnorm=I=-14:TP=-1.0:LRA=7,afade=t=out:st={total - 0.35:.2f}:d=0.35"),
            "-ar", str(SR), "-c:a", "libmp3lame", "-b:a", "256k",
            "-metadata", f"title={v.titulo}", str(out)], check=True)


# ---------------------------------------------------------------- estacoes
ECO_NOME = "aecho=0.9:0.7:170|340|510:0.45|0.28|0.15"
REVERB_80 = "aecho=0.8:0.75:60|110|170:0.4|0.3|0.2"
GRAVE_SUB = "equalizer=f=110:t=q:w=1:g=4,aecho=0.85:0.75:250|500:0.35|0.18"
STUTTER = "aecho=1:1:110|220|330:0.7|0.5|0.3"


PASTA_DA_ESTACAO = {"rewind": "02_Rewind_80_90", "subzero": "03_SubZero_140",
                    "baile": "06_Baile_da_Rua"}


def estacoes() -> dict[str, Vinheta]:
    d = _estacoes()
    for i, (k, v) in enumerate(d.items()):
        v.pasta_musica = PASTA_DA_ESTACAO.get(k.split("_")[0])
        v.semente_musica = 100 + i
    return d


def _estacoes() -> dict[str, Vinheta]:
    return {
        # Roteiro no formato das radios do GTA: locutor com personagem, piada curta, nome da
        # radio no soco final; gancho curto em ingles (universal) + fala em portugues.
        "rewind": Vinheta("Vinheta Rewind 80/90", [
            ("0", S(lambda: tape_rewind(1.4))),                                   # 0
            ("fim:0+0.02", S(play_click)),                                         # 1
            ("fim:1+0.05", V(Fala("Rewind the tape, baby!", lingua="en",          # 2
                                  animacao=1.0))),
            ("fim:2+0.15", V(Fala("Rebobinei tanto essa fita que a caneta Bic pediu aposentadoria!",  # 3
                                  animacao=0.95))),
            ("fim:3+0.15", V(Fala("Rewind, oitenta e noventa!",                    # 4
                                  extra="aecho=0.9:0.6:200|400:0.3|0.15", ganho_db=2.0, animacao=1.1))),
            ("antes:4", S(lambda: reverse_whoosh(0.9))),                           # 5
            ("ini:4+0", S(lambda: synth_stab([220, 277.18, 329.63, 440], 1.6, 1.8))),  # 6
            ("ini:4+0", S(lambda: impact(1.8, 60) * 0.7)),                         # 7
        ], cauda_s=0.8),
        # Variacoes so em portugues, trocadilhos de 80 E 90 (uma radio do GTA tem dezenas de IDs).
        "rewind_discada": Vinheta("Vinheta Rewind 80/90 - Internet discada", [
            ("0", S(lambda: modem_discado(1.5))),                                  # 0
            ("fim:0-0.1", V(Fala("Enquanto a internet discada conecta, a gente já tocou três sucessos!",  # 1
                                 animacao=1.0))),
            ("fim:1+0.15", V(Fala("Rewind, oitenta e noventa!",                    # 2
                                  extra="aecho=0.9:0.6:200|400:0.3|0.15", ganho_db=2.0, animacao=1.1))),
            ("antes:2", S(lambda: reverse_whoosh(0.9))),                           # 3
            ("ini:2+0", S(lambda: synth_stab([220, 277.18, 329.63, 440], 1.6, 1.8))),  # 4
            ("ini:2+0", S(lambda: impact(1.8, 60) * 0.7)),                         # 5
        ], cauda_s=0.8),
        "rewind_locadora": Vinheta("Vinheta Rewind 80/90 - Locadora", [
            ("0", S(lambda: tape_rewind(1.2))),                                    # 0
            ("fim:0+0.05", V(Fala("Seja gentil, rebobine!", animacao=1.0))),       # 1
            ("fim:1+0.15", V(Fala("Aqui o flashback nunca paga multa na locadora!",  # 2
                                  animacao=1.0))),
            ("fim:2+0.15", V(Fala("Rewind, oitenta e noventa!",                    # 3
                                  extra="aecho=0.9:0.6:200|400:0.3|0.15", ganho_db=2.0, animacao=1.1))),
            ("antes:3", S(lambda: reverse_whoosh(0.9))),                           # 4
            ("ini:3+0", S(lambda: synth_stab([196, 246.94, 293.66, 392], 1.6, 1.8))),  # 5
            ("ini:3+0", S(lambda: impact(1.8, 60) * 0.7)),                         # 6
        ], cauda_s=0.8),
        "rewind_bichinho": Vinheta("Vinheta Rewind 80/90 - Bichinho virtual", [
            ("0", S(lambda: bip_bichinho(0.9))),                                   # 0
            ("fim:0+0.05", V(Fala("Seu bichinho virtual morreu, mas o flashback tá vivinho da silva!",  # 1
                                  animacao=1.0))),
            ("fim:1+0.1", S(lambda: telefone_toca(1.0) * 0.6)),                    # 2
            ("fim:2+0.05", V(Fala("Atende que é saudade ligando a cobrar!", animacao=1.0))),  # 3
            ("fim:3+0.15", V(Fala("Rewind, oitenta e noventa!",                    # 4
                                  extra="aecho=0.9:0.6:200|400:0.3|0.15", ganho_db=2.0, animacao=1.1))),
            ("antes:4", S(lambda: reverse_whoosh(0.9))),                           # 5
            ("ini:4+0", S(lambda: synth_stab([220, 277.18, 329.63, 440], 1.6, 1.8))),  # 6
            ("ini:4+0", S(lambda: impact(1.8, 60) * 0.7)),                         # 7
        ], cauda_s=0.8),
        "rewind_locutora": Vinheta("Vinheta Rewind 80/90 - Locutora", [
            ("0", S(lambda: tape_rewind(1.2))),                                    # 0
            ("fim:0+0.02", S(play_click)),                                         # 1
            ("fim:1+0.05", V(Fala("Ombreira, laquê e fita cassete: a gente guardou tudo!",  # 2
                                  animacao=1.0, mulher=True))),
            ("fim:2+0.15", V(Fala("Rewind, oitenta e noventa!",                    # 3
                                  extra="aecho=0.9:0.6:200|400:0.3|0.15", ganho_db=2.0,
                                  animacao=1.1, mulher=True))),
            ("antes:3", S(lambda: reverse_whoosh(0.9))),                           # 4
            ("ini:3+0", S(lambda: synth_stab([220, 277.18, 329.63, 440], 1.6, 1.8))),  # 5
            ("ini:3+0", S(lambda: impact(1.8, 60) * 0.7)),                         # 6
        ], cauda_s=0.8),
        # Locutora do GTA conversando com o ouvinte: fala solta, personagem, pouco efeito.
        "rewind_papo": Vinheta("Vinheta Rewind 80/90 - Papo da locutora", [
            ("0", S(play_click)),                                                  # 0
            ("0.15", V(Fala("E aí, você que tá preso no trânsito de Vice City!",   # 1
                            animacao=0.95, mulher=True))),
            ("fim:1+0.25", V(Fala("Relaxa, buzinar não faz o carro da frente andar, mas um flashback faz o tempo voar.",  # 2
                                  animacao=0.9, mulher=True))),
            ("fim:2+0.25", V(Fala("Fica comigo, que agora é só sucesso, na Rewind!",  # 3
                                  animacao=1.0, mulher=True))),
            ("ini:3+0", S(lambda: whoosh(1.2) * 0.5)),                             # 4
            ("fim:3-0.2", S(lambda: synth_stab([220, 277.18, 329.63, 440], 1.6, 1.8) * 0.8)),  # 5
        ], cauda_s=1.0),
        # Dupla no ar, lembrando o passado e rindo junto (risadas sobrepostas de proposito).
        # Dupla solta, sem risadas: falas curtas, de reacao ("Lembro!", "Pois é..."), uma entrando
        # um pouco antes da outra acabar (sobreposicao de ~0,1 s) para soar como conversa.
        "rewind_dupla_solta": Vinheta("Vinheta Rewind 80/90 - Dupla solta", [
            ("0", S(play_click)),                                                  # 0
            ("0.15", V(Fala("Ei, lembra da fita K7?", animacao=0.85))),            # 1 ele
            ("fim:1-0.1", V(Fala("Lembro! Eu gravava a rádio inteira.",            # 2 ela
                                 animacao=0.85, mulher=True))),
            ("fim:2+0.1", V(Fala("E o locutor falava em cima do refrão!",          # 3 ele
                                 animacao=0.9))),
            ("fim:3-0.05", V(Fala("Pois é... agora o chato somos nós.",            # 4 ela
                                  animacao=0.85, mulher=True))),
            ("fim:4+0.1", V(Fala("Então aperta o rec!", animacao=0.95))),          # 5 ele
            ("fim:5+0.2", V(Fala("Rewind,", animacao=1.05, ganho_db=2.0,           # 6 ele
                                 extra="aecho=0.9:0.6:200|400:0.3|0.15"))),
            ("fim:6+0.0", V(Fala("oitenta e noventa!", animacao=1.05, ganho_db=2.0,  # 7 ela
                                 mulher=True, extra="aecho=0.9:0.6:200|400:0.3|0.15"))),
            ("antes:6", S(lambda: reverse_whoosh(0.9))),                           # 8
            ("ini:6+0", S(lambda: synth_stab([220, 277.18, 329.63, 440], 1.6, 1.8))),  # 9
            ("ini:6+0", S(lambda: impact(1.8, 60) * 0.6)),                         # 10
        ], cauda_s=0.9),
        # Dupla de locutores conversando (formato de algumas radios do GTA).
        "rewind_dupla": Vinheta("Vinheta Rewind 80/90 - Dupla", [
            ("0", S(lambda: modem_discado(1.2))),                                  # 0
            ("fim:0-0.1", V(Fala("Ô, desliga essa internet que eu preciso usar o telefone!",  # 1
                                 animacao=1.0, mulher=True))),
            ("fim:1+0.2", V(Fala("Calma, tô baixando uma música, faltam só três dias!",  # 2
                                 animacao=1.0))),
            ("fim:2+0.2", V(Fala("Esquece isso, aqui toca agora!", animacao=1.0, mulher=True))),  # 3
            ("fim:3+0.15", V(Fala("Rewind, oitenta e noventa!",                    # 4
                                  extra="aecho=0.9:0.6:200|400:0.3|0.15", ganho_db=2.0, animacao=1.1))),
            ("antes:4", S(lambda: reverse_whoosh(0.9))),                           # 5
            ("ini:4+0", S(lambda: synth_stab([220, 277.18, 329.63, 440], 1.6, 1.8))),  # 6
            ("ini:4+0", S(lambda: impact(1.8, 60) * 0.7)),                         # 7
        ], cauda_s=0.8),
        "subzero": Vinheta("Vinheta SubZero 140", [
            ("antes:1", S(lambda: riser(2.3))),                                    # 0
            ("2.3", S(lambda: impact(2.4, 45))),                                   # 1
            ("ini:1+0.05", V(Fala("SubZero! One forty!", lingua="en",              # 2
                                  extra=GRAVE_SUB, ganho_db=1.5, animacao=1.0))),
            ("fim:2+0.05", S(lambda: wobble(140, 2.6))),                           # 3
            ("ini:3+0.3", V(Fala("Se o retrovisor não tremer, aumenta mais!",      # 4
                                 ganho_db=2.0, animacao=1.0))),
            ("fim:4+0.05", S(lambda: impact(1.6, 50) * 0.8)),                      # 5
        ], cauda_s=0.6),
        "baile": Vinheta("Vinheta Baile da Rua", [
            ("0", S(lambda: scratch(0.7))),                                        # 0
            ("0.55", S(lambda: batida(130, 9.0, "funk") * 0.8)),                   # 1
            ("0.7", V(Fala("Abre o vidro, aumenta o grave e deixa a vizinhança reclamar!",  # 2
                           ganho_db=2.0, animacao=1.0))),
            ("fim:2+0.25", V(Fala("Baile da Rua!",                                  # 3
                                  extra=STUTTER, ganho_db=2.0, animacao=1.1))),
            ("antes:3", S(lambda: riser(1.2))),                                    # 4
            ("ini:3-0.2", S(lambda: scratch(0.4))),                                # 5
            ("ini:3+0", S(lambda: impact(1.8, 55))),                               # 6
            ("fim:3+0.3", V(Fala("Turn it up!", lingua="en",                       # 7
                                 ganho_db=2.0, animacao=1.0))),
        ], cauda_s=0.5),
    }


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--estacao")
    ap.add_argument("--out", type=Path)
    ap.add_argument("--lista", action="store_true")
    ap.add_argument("--ref", type=Path, help="WAV da sua voz para clonar (ex.: tools/minha_voz_ref.wav)")
    a = ap.parse_args()
    if a.ref:
        VOZ_REF = a.ref.resolve()
    if a.lista:
        for k, v in estacoes().items():
            print(f"{k:10s} {v.titulo}")
    else:
        montar(estacoes()[a.estacao], a.out)
