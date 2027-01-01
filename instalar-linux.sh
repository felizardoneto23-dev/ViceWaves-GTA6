#!/usr/bin/env bash
set -euo pipefail

# Instalador / atualizador nativo Linux do ViceWaves para PengVIn + VISE.
# Uso:
#   curl -sSfL https://raw.githubusercontent.com/felizardoneto23-dev/ViceWaves-GTA6/main/instalar-linux.sh | bash
#   ./instalar-linux.sh [--repo DIR] [--pack FILE] [--no-pack]

REPO_URL="https://github.com/felizardoneto23-dev/ViceWaves-GTA6.git"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
CACHE_HOME="${XDG_CACHE_HOME:-$HOME/.cache}"
PENGVIN_DATA="$DATA_HOME/PengVIn"
PENGVIN_SRC="$PENGVIN_DATA/current/source"
MODS_ROOT="$PENGVIN_DATA/mods"
MOD_DIR="$MODS_ROOT/vicewaves"
VISE_SCRIPTS_DIR="$MODS_ROOT/.pengvin/data/vise/scripts"
STATE_TOML="$MODS_ROOT/.pengvin/state.toml"
CACHE_DIR="$CACHE_HOME/vicewaves-pengvin"

REPO_ARG=""
PACK_ARG=""
NO_PACK=false

while [[ $# -gt 0 ]]; do
  case "$1" in
    --repo)
      [[ $# -ge 2 ]] || { echo "ERRO: --repo precisa de um caminho." >&2; exit 2; }
      REPO_ARG="$2"; shift 2 ;;
    --repo=*)
      REPO_ARG="${1#--repo=}"; shift ;;
    --pack)
      [[ $# -ge 2 ]] || { echo "ERRO: --pack precisa de um caminho." >&2; exit 2; }
      PACK_ARG="$2"; shift 2 ;;
    --pack=*)
      PACK_ARG="${1#--pack=}"; shift ;;
    --no-pack)
      NO_PACK=true; shift ;;
    -h|--help)
      sed -n '4,8p' "${BASH_SOURCE[0]:-$0}" 2>/dev/null || echo "Uso: instalar-linux.sh [--repo DIR] [--pack FILE] [--no-pack]"
      exit 0 ;;
    *)
      echo "ERRO: opcao desconhecida: $1" >&2; exit 2 ;;
  esac
done

say() { printf '\n==> %s\n' "$*"; }
die() { printf '\nERRO: %s\n' "$*" >&2; exit 1; }

# 1. Recusa rodar com o jogo aberto
if pgrep -f 'pengvin run' >/dev/null 2>&1; then
  die "O jogo esta aberto no PengVIn. Feche o GTA VI antes de instalar ou atualizar o ViceWaves."
fi

# 2. Confere ferramentas necessarias
missing=()
for cmd in git cargo cc curl python3; do
  command -v "$cmd" >/dev/null 2>&1 || missing+=("$cmd")
done
if (( ${#missing[@]} > 0 )); then
  die "Faltam ferramentas para compilar o mod: ${missing[*]}. Instale-as (ex.: base-devel, rustup, curl, python) e rode de novo."
fi

# 3. Confere instalacao do PengVIn + SDK de mods
if [[ ! -d "$PENGVIN_SRC/crates/pengvin-mod" || ! -d "$PENGVIN_SRC/mods/vise-bridge" ]]; then
  die "PengVIn nao encontrado em '$PENGVIN_DATA' (faltam crates/pengvin-mod ou mods/vise-bridge). Instale/abra o PengVIn primeiro."
fi

# 4. Resolve repositorio fonte
if [[ -n "$REPO_ARG" ]]; then
  REPO="$(realpath "$REPO_ARG")"
  [[ -f "$REPO/audio-plugin/Cargo.toml" && -f "$REPO/pengvin/src/lib.rs" ]] || \
    die "Repositorio invalido em '$REPO'."
elif [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then
  SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  if [[ -f "$SCRIPT_DIR/audio-plugin/Cargo.toml" && -f "$SCRIPT_DIR/pengvin/src/lib.rs" ]]; then
    REPO="$SCRIPT_DIR"
  else
    REPO="$CACHE_DIR/repo"
  fi
else
  REPO="$CACHE_DIR/repo"
fi

if [[ "$REPO" == "$CACHE_DIR/repo" ]]; then
  mkdir -p "$CACHE_DIR"
  if [[ -d "$REPO/.git" ]]; then
    say "Atualizando codigo do ViceWaves"
    git -C "$REPO" fetch --depth 1 origin main
    git -C "$REPO" reset --hard origin/main
  else
    say "Baixando codigo do ViceWaves"
    git clone --depth 1 --branch main "$REPO_URL" "$REPO"
  fi
fi

# 5. Le versao do audio-plugin/Cargo.toml
VERSION="$(python3 - "$REPO/audio-plugin/Cargo.toml" <<'PY'
import re, sys, pathlib
text = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
m = re.search(r'^version\s*=\s*"([^"]+)"', text, re.MULTILINE)
if not m:
    sys.exit("Nao foi possivel ler a versao de audio-plugin/Cargo.toml")
print(m.group(1))
PY
)"
say "Preparando ViceWaves v$VERSION (PengVIn nativo Linux)"

# 6. Gera crate ponte temporario apontando para o SDK do PengVIn instalado
BUILD_DIR="$CACHE_DIR/build"
TARGET_DIR="$CACHE_DIR/target"
mkdir -p "$BUILD_DIR/src"

python3 - "$BUILD_DIR/Cargo.toml" "$VERSION" "$PENGVIN_SRC" "$REPO" <<'PY'
import sys, pathlib
out, ver, pv_src, repo = sys.argv[1:5]
def q(p: str) -> str:
    return '"' + p.replace('\\', '\\\\').replace('"', '\\"') + '"'
content = f"""[package]
name = "vicewaves-pengvin"
version = {q(ver)}
edition = "2024"
license = "MIT"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
pengvin-mod = {{ path = {q(pv_src + '/crates/pengvin-mod')} }}
vise-bridge = {{ path = {q(pv_src + '/mods/vise-bridge')} }}
vicewaves_audio = {{ path = {q(repo + '/audio-plugin')} }}

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1

[workspace]
"""
pathlib.Path(out).write_text(content, encoding="utf-8")
PY

cp -f "$REPO/pengvin/src/lib.rs" "$BUILD_DIR/src/lib.rs"

# 7. Compila libvicewaves_pengvin.so
say "Compilando libvicewaves_pengvin.so (pode levar alguns minutos na primeira vez)"
CARGO_TARGET_DIR="$TARGET_DIR" cargo build --release --manifest-path "$BUILD_DIR/Cargo.toml"
BUILT_SO="$TARGET_DIR/release/libvicewaves_pengvin.so"
[[ -f "$BUILT_SO" ]] || die "Biblioteca compilada nao encontrada em $BUILT_SO."

# 8. Instala arquivos do mod sem apagar musicas, clubs.json ou estado
say "Instalando em $MOD_DIR"
mkdir -p "$MOD_DIR/scripts/lib" "$MOD_DIR/scripts/vicewaves_stations" "$MODS_ROOT/.pengvin"

install -m 0755 "$BUILT_SO" "$MOD_DIR/libvicewaves_pengvin.so"
python3 - "$REPO/pengvin/mod.toml" "$MOD_DIR/mod.toml" "$VERSION" <<'PY'
import re, sys, pathlib
src, dst, ver = sys.argv[1:4]
text = pathlib.Path(src).read_text(encoding="utf-8")
text = re.sub(r'^version\s*=\s*"[^"]+"', f'version = "{ver}"', text, count=1, flags=re.MULTILINE)
text = re.sub(r'v\d+\.\d+\.\d+', f'v{ver}', text, count=1)
pathlib.Path(dst).write_text(text, encoding="utf-8")
PY
install -m 0644 "$REPO/pengvin/README.md" "$MOD_DIR/README.md"

for s in vicewaves.luau smart_trunk.luau vicewaves_club_dancers.luau vicewaves_volume.luau; do
  if [[ -f "$REPO/luau/$s" ]]; then
    install -m 0644 "$REPO/luau/$s" "$MOD_DIR/scripts/$s"
  fi
done

if [[ -f "$REPO/luau/lib/vicewaves_bridge.luau" && ! -f "$MOD_DIR/scripts/lib/vicewaves_bridge.luau" ]]; then
  install -m 0644 "$REPO/luau/lib/vicewaves_bridge.luau" "$MOD_DIR/scripts/lib/vicewaves_bridge.luau"
fi

# Espelha scripts ativos se o VISE ja tiver sua pasta de dados criada
if [[ -d "$VISE_SCRIPTS_DIR" ]]; then
  for s in vicewaves.luau smart_trunk.luau; do
    if [[ -f "$REPO/luau/$s" ]]; then
      install -m 0644 "$REPO/luau/$s" "$VISE_SCRIPTS_DIR/$s"
    fi
  done
fi

# Semeia estacoes de exemplo SOMENTE se ainda nao houver nenhuma pasta 0*_* instalada
STATIONS_DIR="$MOD_DIR/scripts/vicewaves_stations"
if ! find "$STATIONS_DIR" -maxdepth 1 -mindepth 1 -type d -name '0*_*' | grep -q .; then
  if [[ -d "$REPO/stations" ]]; then
    say "Primeira instalacao: copiando estacoes de exemplo"
    cp -rn "$REPO/stations/." "$STATIONS_DIR/"
  fi
fi

# 9. Ativa vicewaves = true em state.toml preservando os demais mods
python3 - "$STATE_TOML" <<'PY'
import re, sys, pathlib
p = pathlib.Path(sys.argv[1])
p.parent.mkdir(parents=True, exist_ok=True)
if not p.exists():
    p.write_text("[enabled]\nvicewaves = true\n", encoding="utf-8")
    sys.exit(0)
text = p.read_text(encoding="utf-8")
if re.search(r'^vicewaves\s*=', text, re.MULTILINE):
    text = re.sub(r'^vicewaves\s*=.*$', 'vicewaves = true', text, flags=re.MULTILINE)
elif re.search(r'^\[enabled\]\s*$', text, re.MULTILINE):
    text = re.sub(r'^(\[enabled\]\s*)$', r'\1\nvicewaves = true', text, count=1, flags=re.MULTILINE)
else:
    if text and not text.endswith("\n"):
        text += "\n"
    text += "\n[enabled]\nvicewaves = true\n"
p.write_text(text, encoding="utf-8")
PY

# 10. Suporte opcional ao Pack Completo via pack-manifest.json
MANIFEST=""
if [[ "$NO_PACK" == false ]]; then
  if [[ -n "$PACK_ARG" ]]; then
    MANIFEST="$(realpath "$PACK_ARG")"
    [[ -f "$MANIFEST" ]] || die "Manifesto do pack nao encontrado: $MANIFEST"
  elif [[ -f "$PWD/pack-manifest.json" ]]; then
    MANIFEST="$PWD/pack-manifest.json"
  elif [[ -f "$HOME/Downloads/pack-manifest.json" ]]; then
    MANIFEST="$HOME/Downloads/pack-manifest.json"
  fi
fi

if [[ -n "$MANIFEST" ]]; then
  say "Verificando pack de musicas em $MANIFEST"
  python3 - "$MANIFEST" "$STATIONS_DIR" "$CACHE_DIR" <<'PY'
import hashlib, json, pathlib, shutil, stat, subprocess, sys, zipfile

manifest_path = pathlib.Path(sys.argv[1])
stations_dir = pathlib.Path(sys.argv[2])
cache_dir = pathlib.Path(sys.argv[3])

m = json.loads(manifest_path.read_text(encoding="utf-8-sig"))
for field in ("version", "url", "sha256", "size_bytes"):
    if not m.get(field):
        sys.exit(f"ERRO: pack-manifest.json sem campo '{field}'.")

pack_ver = str(m["version"]).strip()
url = str(m["url"]).strip()
expected_sha = str(m["sha256"]).strip().lower()
expected_size = int(m["size_bytes"])

if not url.startswith("https://"):
    sys.exit("ERRO: URL do pack precisa ser https://.")

ver_file = stations_dir / ".pack_version"
if ver_file.is_file() and ver_file.read_text(encoding="utf-8").strip() == pack_ver:
    print(f"Pack v{pack_ver} ja esta instalado — pulando download.")
    sys.exit(0)

cache_dir.mkdir(parents=True, exist_ok=True)
zip_path = cache_dir / f"pack-v{pack_ver}.zip"
print(f"Baixando Pack v{pack_ver} ({expected_size / (1024**3):.2f} GB)...")
subprocess.check_call(["curl", "-fSL", "-C", "-", "--retry", "3", "-o", str(zip_path), url])

actual_size = zip_path.stat().st_size
if actual_size != expected_size:
    sys.exit(f"ERRO: tamanho do download ({actual_size}) difere do manifesto ({expected_size}).")

h = hashlib.sha256()
with open(zip_path, "rb") as f:
    for chunk in iter(lambda: f.read(1 << 20), b""):
        h.update(chunk)
if h.hexdigest() != expected_sha:
    sys.exit("ERRO: SHA-256 do pack nao confere com o manifesto.")

print("SHA-256 conferido! Extraindo musicas (preservando clubs.json e historico)...")
with zipfile.ZipFile(zip_path) as zf:
    for info in zf.infolist():
        if info.is_dir():
            continue
        mode = (info.external_attr >> 16) & 0o170000
        if mode == stat.S_IFLNK:
            sys.exit(f"ERRO: symlink nao permitido no pack: {info.filename}")
        rel = pathlib.PurePosixPath(info.filename)
        if rel.is_absolute() or ".." in rel.parts:
            sys.exit(f"ERRO: caminho inseguro no pack: {info.filename}")
        parts = rel.parts
        if "vicewaves_stations" in parts:
            parts = parts[parts.index("vicewaves_stations") + 1:]
        if not parts:
            continue
        name = parts[-1]
        if name.startswith(".vicewaves_") or (name == "clubs.json" and (stations_dir / "clubs.json").exists()):
            continue
        dst = stations_dir.joinpath(*parts)
        dst.parent.mkdir(parents=True, exist_ok=True)
        with zf.open(info) as inp, open(dst, "wb") as out:
            shutil.copyfileobj(inp, out)

ver_file.write_text(pack_ver + "\n", encoding="utf-8")
zip_path.unlink(missing_ok=True)
print(f"Pack v{pack_ver} instalado com sucesso!")
PY
fi

# 11. Resumo final e aviso do VISE
say "ViceWaves v$VERSION instalado com sucesso!"
if [[ -f "$MODS_ROOT/vise/libvise.so" ]]; then
  echo "  VISE: instalado ✓"
else
  echo "  ATENCAO: o mod VISE ainda nao esta instalado!"
  echo "           Abra o PengVIn -> Mods -> Explorar -> instale e ative o VISE."
fi
if [[ -z "$MANIFEST" && "$NO_PACK" == false ]]; then
  echo "  Musicas: coloque o pack-manifest.json (do Discord #baixar-packs) em ~/Downloads e rode este comando de novo,"
  echo "           ou passe --pack /caminho/para/pack-manifest.json"
fi
echo ""
echo "No jogo: F3 (ou LB + D-Pad Cima) abre o painel | Tab alterna para Extras & Mods | F6 clima."
