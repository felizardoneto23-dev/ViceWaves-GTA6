#!/usr/bin/env python3
"""Testa a imersao com o vicewaves.luau de verdade, sem o jogo.
  1. casos.luau: so as contas (batida, ouvido de balada, rua na chuva), milhares de situacoes;
  2. roteiro.luau: o mod inteiro rodando num jogo de mentira (jogo_falso.luau).
Uso: teste.py [caminho do interpretador luau]"""
import os, subprocess, sys, tempfile
aqui = os.path.dirname(os.path.abspath(__file__)); raiz = os.path.dirname(os.path.dirname(aqui))
ler = lambda *p: open(os.path.join(*p), encoding="utf-8").read()
luau = sys.argv[1] if len(sys.argv) > 1 else "luau"
src = ler(raiz, "luau", "vicewaves.luau")
def roda(code):
    with tempfile.NamedTemporaryFile("w", suffix=".luau", delete=False, encoding="utf-8") as f:
        f.write(code)
    r = subprocess.run([luau, "-O1", f.name]).returncode
    os.unlink(f.name)
    return r
a, b = src.index("Guard.im = {"), src.index("function Guard.note_hit(veh: string)")
r1 = roda("local Guard: any = {}\nlocal vise: any = { storage = { get = function() return nil end } }\n" + src[a:b] + "\n" + ler(aqui, "casos.luau"))
troca = 'local VehicleHelpers = require("vehicle_helpers")'
assert src.count(troca) == 1
inteiro = src.replace(troca, "local VehicleHelpers = FAKE_VH").replace("--!strict", "--")
r2 = roda(ler(aqui, "jogo_falso.luau") + "\n" + inteiro + "\n" + ler(aqui, "roteiro.luau"))
sys.exit(r1 or r2)
