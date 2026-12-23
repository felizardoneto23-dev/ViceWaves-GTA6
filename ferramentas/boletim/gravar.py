#!/usr/bin/env python3
"""Grava as falas do boletim do tempo (audio-plugin/boletim/*.ogg) com a voz livre Kokoro.
Precisa de kokoro-onnx, soundfile e scipy, e dos dois arquivos do modelo na pasta passada:
  gravar.py <pasta com kokoro-v1.0.onnx e voices-v1.0.bin>"""
import os, sys, numpy as np, soundfile as sf
from scipy.signal import butter, sosfilt
from kokoro_onnx import Kokoro

FALAS = {
    "manha_praia_1": "Bom dia, Leonida! A previsão de hoje é sol. Sol, e mais sol. Nenhuma nuvem de chuva à vista. Protetor solar, e pé na areia.",
    "manha_praia_2": "Boletim do tempo. Dia lindo, de ponta a ponta. Se você estava esperando um sinal pra ir à praia, é este aqui.",
    "manha_nuvens_1": "Boletim do tempo. Hoje o sol brinca de esconde-esconde com as nuvens. Chuva? Pouco provável. Pode sair sem medo.",
    "manha_nuvens_2": "Bom dia! Céu com nuvens, principalmente no começo da tarde. À noite, abre tudo. Boa pra passear.",
    "manha_mormaco_1": "Boletim do tempo. Aproveita a manhã, porque o calor vai cobrar. No meio da tarde, arma um temporal daqueles.",
    "manha_mormaco_2": "Bom dia! Sol forte agora, e o mormaço subindo. De tarde, tem trovão. Se for de moto, volta cedo.",
    "manha_passageira_1": "Boletim do tempo. Uma pancada rápida perto da hora do almoço, e mais uma garoa no fim da tarde. Mas passa logo.",
    "manha_passageira_2": "Bom dia! Sol, chuva, e sol de novo. É aquele dia em que Leonida não se decide.",
    "manha_noite_de_chuva_1": "Boletim do tempo. O dia é todo de sol. Mas leva o guarda-chuva, porque de noite, cai o mundo.",
    "manha_noite_de_chuva_2": "Bom dia! Durante o dia, nada de chuva. Quando escurecer, muda tudo. Noite boa pra ouvir a chuva no teto do carro.",
    "manha_cinza_1": "Boletim do tempo. Manhã cinza, com garoa fina. O sol só dá as caras de tarde. Pista molhada, dirige com calma.",
    "manha_manha_de_neblina_1": "Boletim do tempo. Neblina baixa agora cedo. Farol ligado, e sem pressa. No meio da manhã, o sol abre.",
    "manha_noite_de_neblina_1": "Boletim do tempo. Dia aberto, sem chuva. Mas de madrugada, desce uma neblina pesada. Cuidado na estrada.",
    "manha_furacao_1": "Atenção. Alerta de furacão para o fim da tarde. A chuva começa logo depois do almoço. Resolva o que precisar pela manhã, e procure abrigo.",
    "manha_furacao_2": "Boletim especial do tempo. Tem furacão chegando em Leonida. Ele deve bater no fim da tarde. Não fique na praia.",
    "perto_chuva_1": "Olha pro céu. Daqui a pouco, começa a chover. Fecha o vidro.",
    "perto_chuva_2": "Atualização do tempo. A chuva está chegando. Quem está de moto, procura um teto.",
    "perto_chuva_3": "Está vendo essas nuvens? É chuva. E é daqui a pouco.",
    "perto_temporal_1": "Atualização do tempo. Vem temporal aí. Com raio, vento, e muita água.",
    "perto_temporal_2": "Atenção pra quem está na rua. O céu está fechando, e vem temporal. Dirige com calma.",
    "perto_furacao_1": "Atenção, Leonida. O furacão está chegando. Saia da rua, e procure um lugar seguro.",
    "perto_neblina_1": "Atualização do tempo. A neblina está descendo. Farol baixo, e atenção redobrada.",
    "fim_furacao_1": "O pior já passou. O furacão perdeu força, e a chuva vai diminuindo. Dirige com cuidado, tem muita coisa no caminho.",
}
SR = 24000

def vinheta() -> np.ndarray:
    """Duas notas de sino bem curtas: avisam que e o boletim, sem assustar."""
    out = np.zeros(int(SR * 0.62), np.float32)
    for quando, hz in ((0.0, 659.26), (0.16, 987.77)):
        n = int(SR * 0.45); t = np.arange(n) / SR
        nota = (np.sin(2 * np.pi * hz * t) + 0.35 * np.sin(2 * np.pi * hz * 2.0 * t)) * np.exp(-t * 9.0)
        i = int(SR * quando); out[i:i + n] += (nota * np.minimum(1.0, t / 0.004) * 0.16)[: len(out) - i]
    return out

def radio(x: np.ndarray) -> np.ndarray:
    """Voz de locutora: tira o ronco, aproxima e segura os picos."""
    x = sosfilt(butter(2, 95, "highpass", fs=SR, output="sos"), x)
    x = x + 0.22 * sosfilt(butter(2, [2200, 6500], "bandpass", fs=SR, output="sos"), x)
    env, g = 0.0, np.empty_like(x); a, r = 1 - np.exp(-1 / (0.004 * SR)), 1 - np.exp(-1 / (0.14 * SR))
    for i, v in enumerate(np.abs(x)):
        env += (v - env) * (a if v > env else r)
        g[i] = 1.0 if env < 0.09 else (0.09 / env) ** 0.55
    x = x * g
    return x * (0.115 / np.sqrt(np.mean(x[np.abs(x) > 0.01] ** 2)))

if __name__ == "__main__":
    pasta = sys.argv[1]; k = Kokoro(os.path.join(pasta, "kokoro-v1.0.onnx"), os.path.join(pasta, "voices-v1.0.bin"))
    saida = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "audio-plugin", "boletim")
    total = 0.0
    for nome, texto in FALAS.items():
        voz, sr = k.create(texto, voice="pf_dora", speed=1.0, lang="pt-br"); assert sr == SR
        fala = np.clip(radio(voz.astype(np.float64)), -0.95, 0.95).astype(np.float32)
        x = np.concatenate([vinheta(), fala, np.zeros(int(SR * 0.15), np.float32)])
        with sf.SoundFile(os.path.join(saida, nome + ".ogg"), "w", SR, 1, format="OGG", subtype="VORBIS", compression_level=0.6) as f:
            for i in range(0, len(x), 4096): f.write(x[i:i + 4096])
        total += len(x) / SR; print(f"{nome:28s} {len(x)/SR:5.1f}s pico {np.abs(x).max():.2f}")
    print(f"total {total:.0f}s")
