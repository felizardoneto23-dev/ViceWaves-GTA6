"""Troca trechos de mensagens que o bot ja postou, preservando banner, botoes e anexos.
Uso: TOKEN=... python tools/editar-discord.py docs/discord/edicoes.json [--gravar]
O arquivo e uma lista de {"canal", "mensagem", "trocas": [[antigo, novo], ...]}.
Sem --gravar so confere. Nao imprime o conteudo das mensagens (os registros do Actions sao publicos)."""
import json, os, sys, time, urllib.error, urllib.request

API = "https://discord.com/api/v10"
CAMPOS = ("title", "description", "url", "color", "timestamp", "footer", "image", "thumbnail", "author", "fields")


def api(rota, metodo="GET", corpo=None):
    for _ in range(4):
        req = urllib.request.Request(API + rota, method=metodo, data=None if corpo is None else json.dumps(corpo).encode(), headers={
            "Authorization": "Bot " + os.environ["TOKEN"], "Content-Type": "application/json",
            "User-Agent": "DiscordBot (https://github.com/felizardoneto23-dev/ViceWaves-GTA6, 1.0)"})
        try:
            with urllib.request.urlopen(req, timeout=30) as r:
                return json.load(r)
        except urllib.error.HTTPError as e:
            if e.code != 429:
                sys.exit(f"Discord respondeu {e.code}")
            time.sleep(3)
    sys.exit("Discord pediu para esperar demais")


def trocar(v, antigo, novo, conta):
    if isinstance(v, str):
        conta[0] += v.count(antigo)
        return v.replace(antigo, novo)
    if isinstance(v, list):
        return [trocar(x, antigo, novo, conta) for x in v]
    if isinstance(v, dict):
        return {k: trocar(x, antigo, novo, conta) for k, x in v.items()}
    return v


gravar = "--gravar" in sys.argv
prontas, erros = [], 0
for ed in json.load(open(sys.argv[1], encoding="utf-8")):
    rota = f"/channels/{ed['canal']}/messages/{ed['mensagem']}"
    m = api(rota)
    corpo = {"content": m["content"], "embeds": [], "attachments": [{"id": a["id"]} for a in m["attachments"]]}
    for e in m["embeds"]:
        if e.get("type", "rich") != "rich":
            continue
        e = {k: e[k] for k in CAMPOS if k in e}
        for k in ("image", "thumbnail"):  # banner anexado: volta a apontar para o proprio anexo
            if k in e:
                url = e[k]["url"]
                e[k] = {"url": "attachment://" + url.split("?")[0].rsplit("/", 1)[1] if "/attachments/" in url else url}
        if "footer" in e:
            e["footer"] = {"text": e["footer"]["text"]}
        corpo["embeds"].append(e)
    mudou = False
    for antigo, novo in ed["trocas"]:
        conta, feita = [0], [0]
        trocar([corpo["content"], corpo["embeds"]], novo, novo, feita)
        if feita[0]:
            print(ed["mensagem"], "trecho ja estava trocado")
            continue
        n = {k: trocar(corpo[k], antigo, novo, conta) for k in ("content", "embeds")}
        if conta[0] != 1:
            print(ed["mensagem"], f"ERRO: trecho encontrado {conta[0]} vezes")
            erros += 1
            continue
        corpo.update(n)
        mudou = True
    grande = len(corpo["content"]) > 2000 or any(len(e.get("description", "")) > 4096 or any(len(f["value"]) > 1024 for f in e.get("fields", [])) for e in corpo["embeds"])
    if grande:
        print(ed["mensagem"], "ERRO: passou do limite de tamanho do Discord")
        erros += 1
    if mudou:
        prontas.append((rota, corpo, ed["mensagem"], len(m["attachments"]), len(m["embeds"])))
if erros:
    sys.exit(f"{erros} problema(s): nada foi alterado")
for rota, corpo, mid, anexos, embeds in prontas:
    if not gravar:
        print(mid, "conferida, pronta para editar")
        continue
    r = api(rota, "PATCH", corpo)
    print(mid, "editada; anexos", anexos, "->", len(r["attachments"]), "| blocos", embeds, "->", len(r["embeds"]))
