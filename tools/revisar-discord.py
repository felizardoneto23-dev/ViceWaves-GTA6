"""Revisa o servidor ou reposta o pack-manifest.json. Os registros do Actions sao publicos, entao
nunca imprime texto de membros nem o link do pack.
  revisar                 : lista as mensagens do bot em todos os canais e testa os pack-manifest.json
  repostar <canal> <msg>  : posta de novo, igual, uma mensagem do bot com o anexo (nao apaga a antiga)"""
import hashlib, json, os, re, sys, time, urllib.error, urllib.request, uuid

API = "https://discord.com/api/v10"
SERVIDOR = "1582451138316337256"
CAMPOS = ("title", "description", "url", "color", "timestamp", "footer", "image", "thumbnail", "author", "fields")
UA = "DiscordBot (https://github.com/felizardoneto23-dev/ViceWaves-GTA6, 1.0)"


def api(rota, metodo="GET", dados=None, tipo="application/json", falha=True):
    for _ in range(5):
        req = urllib.request.Request(API + rota, method=metodo, data=dados, headers={
            "Authorization": "Bot " + os.environ["TOKEN"], "Content-Type": tipo, "User-Agent": UA})
        try:
            with urllib.request.urlopen(req, timeout=60) as r:
                return json.load(r)
        except urllib.error.HTTPError as e:
            if e.code == 429:
                time.sleep(3)
                continue
            if falha:
                sys.exit(f"Discord respondeu {e.code}")
            return None
    sys.exit("Discord pediu para esperar demais")


def baixar(url, faixa=None):
    h = {"User-Agent": "Mozilla/5.0"}
    if faixa:
        h["Range"] = faixa
    with urllib.request.urlopen(urllib.request.Request(url, headers=h), timeout=60) as r:
        return r.read(1 << 20), r.headers


def testar_manifesto(bruto):
    m = json.loads(bruto.decode("utf-8-sig"))
    falta = [c for c in ("version", "name", "url", "sha256", "size_bytes") if not m.get(c)]
    if falta:
        return "ERRO: faltam campos " + ", ".join(falta)
    try:
        ini, h = baixar(m["url"], "bytes=0-1")
    except Exception as e:  # noqa: BLE001 - so o tipo, para nao imprimir o link
        return f"ERRO: o link do pack nao respondeu ({type(e).__name__})"
    total = (h.get("Content-Range") or "").rsplit("/", 1)[-1]
    ok = ini[:2] == b"PK" and total == str(m["size_bytes"])
    return f"pack v{m['version']}, link {'FUNCIONANDO, tamanho confere' if ok else 'ERRO: resposta inesperada do Drive'}, sha256 {m['sha256'][:12]}"


def texto(m):
    p = [m["content"]]
    for e in m["embeds"]:
        p += [e.get("title", ""), e.get("description", "")] + [f["name"] + ": " + f["value"] for f in e.get("fields", [])]
    return re.sub(r"https?://\S*(?:google|goo\.gl)\S*", "[link do pack]", " | ".join(x for x in p if x)).replace("\n", " ")


if sys.argv[1] == "revisar":
    for c in api(f"/guilds/{SERVIDOR}/channels"):
        if c["type"] not in (0, 5):
            continue
        ms = api(f"/channels/{c['id']}/messages?limit=100", falha=False)
        if ms is None:
            print(f"REV #{c['name']}: o bot nao tem acesso")
            continue
        bots = [m for m in ms if m["author"].get("bot")]
        print(f"REV #{c['name']} ({c['id']}, parent={c.get('parent_id')}): {len(bots)} do bot, {len(ms) - len(bots)} de membros")
        for m in reversed(bots):
            t = texto(m)
            print(f"REV   {m['id']} {m['timestamp'][:10]} versoes={sorted(set(re.findall(r'v0[.][0-9]+[.][0-9]+', t)))} anexos={[a['filename'] for a in m['attachments']]} botoes={len(m.get('components', []))} fixada={m['pinned']} :: {t[:230]}")
            for a in m["attachments"]:
                if a["filename"] == "pack-manifest.json":
                    print("REV     manifesto:", testar_manifesto(baixar(a["url"])[0]))
else:
    canal, mid = sys.argv[2:4]
    m = api(f"/channels/{canal}/messages/{mid}")
    arq = [(a["filename"], baixar(a["url"])[0]) for a in m["attachments"]]
    for nome, b in arq:
        if nome == "pack-manifest.json":
            r = testar_manifesto(b)
            print("REV manifesto:", r)
            if "ERRO" in r:
                sys.exit("Nada foi postado")
    embeds = []
    for e in m["embeds"]:
        if e.get("type", "rich") != "rich":
            continue
        e = {k: e[k] for k in CAMPOS if k in e}
        if "footer" in e:
            e["footer"] = {"text": e["footer"]["text"]}
        embeds.append(e)
    corpo = {"content": m["content"], "embeds": embeds, "components": m.get("components", []), "allowed_mentions": {"parse": []},
             "attachments": [{"id": i, "filename": n} for i, (n, _) in enumerate(arq)]}
    lim = uuid.uuid4().hex
    dados = f'--{lim}\r\nContent-Disposition: form-data; name="payload_json"\r\nContent-Type: application/json\r\n\r\n{json.dumps(corpo)}\r\n'.encode()
    for i, (n, b) in enumerate(arq):
        dados += f'--{lim}\r\nContent-Disposition: form-data; name="files[{i}]"; filename="{n}"\r\nContent-Type: application/octet-stream\r\n\r\n'.encode() + b + b"\r\n"
    novo = api(f"/channels/{canal}/messages", "POST", dados + f"--{lim}--\r\n".encode(), f"multipart/form-data; boundary={lim}")
    volta = [hashlib.sha256(baixar(a["url"])[0]).hexdigest() for a in novo["attachments"]]
    print("REV postada:", novo["id"], "| anexo identico:", volta == [hashlib.sha256(b).hexdigest() for _, b in arq], "| blocos", len(m["embeds"]), "->", len(novo["embeds"]))
