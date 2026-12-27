"""Cria (ou confere) um canal de texto no Discord e posta/fixa uma mensagem inicial.
Uso: TOKEN=... python3 tools/criar-canal-discord.py docs/discord/canal-linux-pengvin.json [--gravar]
Idempotente: se o canal ja existir, reutiliza o ID e nao duplica mensagem com o mesmo titulo de embed."""
import json, os, sys, time, urllib.error, urllib.request

API = "https://discord.com/api/v10"
SERVIDOR = "1582451138316337256"
UA = "DiscordBot (https://github.com/felizardoneto23-dev/ViceWaves-GTA6, 1.0)"


def api(rota, metodo="GET", corpo=None, falha=True):
    data = None if corpo is None else json.dumps(corpo).encode("utf-8")
    for _ in range(5):
        req = urllib.request.Request(
            API + rota,
            method=metodo,
            data=data,
            headers={
                "Authorization": "Bot " + os.environ["TOKEN"],
                "Content-Type": "application/json",
                "User-Agent": UA,
            },
        )
        try:
            with urllib.request.urlopen(req, timeout=30) as r:
                raw = r.read()
                return json.loads(raw) if raw else {}
        except urllib.error.HTTPError as e:
            if e.code == 429:
                time.sleep(3)
                continue
            if falha:
                sys.exit(f"Discord respondeu {e.code} em {metodo} {rota}")
            return None
    sys.exit("Discord pediu para esperar demais")


def validar_mensagem(msg):
    if len(msg.get("content", "")) > 2000:
        sys.exit("ERRO: content passou de 2000 caracteres")
    for e in msg.get("embeds", []):
        if len(e.get("title", "")) > 256:
            sys.exit("ERRO: title passou de 256 caracteres")
        if len(e.get("description", "")) > 4096:
            sys.exit("ERRO: description passou de 4096 caracteres")
        for f in e.get("fields", []):
            if len(f.get("name", "")) > 256 or len(f.get("value", "")) > 1024:
                sys.exit("ERRO: field passou do limite do Discord")


spec = json.load(open(sys.argv[1], encoding="utf-8"))
gravar = "--gravar" in sys.argv

nome = spec["nome"]
topico = spec.get("topico", "")
ref_id = spec.get("referencia_canal")
mensagem = spec.get("mensagem")
fixar = bool(spec.get("fixar", False))

if mensagem:
    validar_mensagem(mensagem)

canais = api(f"/guilds/{SERVIDOR}/channels")
existente = next((c for c in canais if c["type"] == 0 and c["name"] == nome), None)

parent_id = None
overwrites = None
if ref_id:
    ref = next((c for c in canais if c["id"] == ref_id), None)
    if ref:
        parent_id = ref.get("parent_id")
        overwrites = ref.get("permission_overwrites")
    else:
        print(f"AVISO: canal de referencia {ref_id} nao encontrado; criara sem categoria/permissoes herdadas.")

if not gravar:
    if existente:
        print(f"CONFERIR: canal #{nome} JA existe ({existente['id']}, parent={existente.get('parent_id')})")
    else:
        print(f"CONFERIR: canal #{nome} sera criado (parent={parent_id}, overwrites={len(overwrites or [])}, fixar={fixar})")
    sys.exit(0)

if existente:
    canal_id = existente["id"]
    print(f"Canal #{nome} ja existe: {canal_id}")
else:
    payload = {"name": nome, "type": 0, "topic": topico}
    if parent_id:
        payload["parent_id"] = parent_id
    if overwrites is not None:
        payload["permission_overwrites"] = overwrites
    criado = api(f"/guilds/{SERVIDOR}/channels", "POST", payload)
    canal_id = criado["id"]
    print(f"Canal criado: #{nome} ({canal_id}, parent={criado.get('parent_id')})")

if mensagem:
    titulo = (mensagem.get("embeds") or [{}])[0].get("title", "")
    msgs = api(f"/channels/{canal_id}/messages?limit=50")
    ja_postada = None
    if titulo:
        for m in msgs:
            if m["author"].get("bot") and any(e.get("title") == titulo for e in m.get("embeds", [])):
                ja_postada = m
                break
    if ja_postada:
        print(f"Mensagem com mesmo titulo ja existe: {ja_postada['id']}")
        msg_id = ja_postada["id"]
        pinned = ja_postada.get("pinned", False)
    else:
        postada = api(f"/channels/{canal_id}/messages", "POST", mensagem)
        msg_id = postada["id"]
        pinned = False
        print(f"Mensagem postada: {msg_id}")

    if fixar and not pinned:
        api(f"/channels/{canal_id}/pins/{msg_id}", "PUT")
        print(f"Mensagem fixada: {msg_id}")
