"""Empacota todo o Pack Completo do ViceWaves (músicas + capas + vinhetas + clubs.json + instalador 1-clique).

Usa ZIP64 sem recompressão (ZIP_STORED) porque os MP3s já são comprimidos — gera um arquivo ~2.6 GB em segundos
sem bater no limite de 2 GB do Compress-Archive do PowerShell 5.1.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import zipfile
from pathlib import Path

DEFAULT_STATIONS_DIR = Path(r"C:\Jogos_C\GTA_VI_Vodka\scripts\vicewaves_stations")
REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_DIST_DIR = REPO_ROOT / "dist"

README_PACK = """ViceWaves — Pack Completo de Músicas, Capas e Vinhetas (v{version})
====================================================================

IMPORTANTE: Primeiro instale o mod principal (código/plugin) baixando o arquivo
`ViceWaves-v{version}-windows-x64.zip` no GitHub e rodando `Instalar_ViceWaves.bat`.

Como instalar ESTE PACK DE MÚSICAS (1 clique):
1. Feche o GTA VI se estiver aberto.
2. Extraia este arquivo `.zip` em qualquer pasta temporária do seu PC.
3. Dê um duplo clique em `Instalar_Pack_ViceWaves.bat`
   (ele encontra a pasta do VODKA, Vodka Continued, Tequila, LMB ou CNF 2.0 automaticamente ou abre a janela para você selecionar;
    copia todas as {stations_count} estações + vinhetas + clubs.json para `scripts\\vicewaves_stations\\`).

Dica: Se o jogo já estiver aberto após copiar manualmente, aperte `F11` dentro do painel `F3`!
"""

INSTALLER_BAT = r"""@echo off
chcp 65001 >nul
setlocal
cd /d "%~dp0"

echo ====================================================================
echo   ViceWaves - Instalador do Pack Completo de Musicas e Vinhetas
echo ====================================================================
echo.

powershell -NoProfile -ExecutionPolicy Bypass -Command ^
  "$ErrorActionPreference='Stop';" ^
  "if (Get-Process vodka, vodka-continued, tequila, larp, larp-znver5, cnf -ErrorAction SilentlyContinue) { Write-Host '[ERRO] Feche o GTA VI antes de instalar o pack!' -ForegroundColor Red; exit 1 }" ^
  "$cands = @((Split-Path -Parent (Get-Location).Path), 'C:\Jogos_C\GTA_VI_Vodka', 'C:\GTA_VI_Vodka', 'C:\VODKA', 'D:\VODKA', 'D:\GTA_VI_Vodka', (Join-Path $env:LOCALAPPDATA 'sherex-amd'), (Join-Path $env:LOCALAPPDATA 'vodka'), (Join-Path $env:LOCALAPPDATA 'vodka-rdna'), 'C:\Jogos_C\GTA_VI_LMB', 'C:\GTA_VI_LMB', 'D:\GTA_VI_LMB', 'C:\LMB', 'D:\LMB', 'C:\Games\LMB', 'C:\Jogos_C\GTA_VI_Tequila', 'C:\GTA_VI_Tequila', 'D:\GTA_VI_Tequila', 'C:\Jogos_C\GTA_VI_CNF2', 'C:\GTA_VI_CNF2', 'D:\GTA_VI_CNF2', 'C:\CNF', 'D:\CNF');" ^
  "function Acha($d) { if ($d) { foreach ($p in @($d, (Join-Path $d 'bin')) + @(Get-ChildItem -LiteralPath $d -Directory -Filter 'cnf-*' -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | ForEach-Object { Join-Path $_.FullName 'bin' })) { foreach ($x in 'vodka.exe', 'vodka-continued.exe', 'tequila.exe', 'larp.exe', 'larp-znver5.exe', 'cnf.exe') { if (Test-Path -LiteralPath (Join-Path $p $x)) { return $p } } } } };" ^
  "$target = Acha $cands[0]; if (-not $target) { $ok = @($cands | ForEach-Object { Acha $_ } | Select-Object -Unique); if ($ok.Count -eq 1) { $target = $ok[0] } elseif ($ok.Count -gt 1) { for ($i = 0; $i -lt $ok.Count; $i++) { Write-Host ('  ' + ($i + 1) + ') ' + $ok[$i]) }; $n = 0; if ([int]::TryParse((Read-Host 'Em qual instalar? Digite o numero'), [ref]$n) -and $n -ge 1 -and $n -le $ok.Count) { $target = $ok[$n - 1] } else { Write-Host '[ERRO] Numero invalido. Nada foi alterado.' -ForegroundColor Red; exit 1 } } };" ^
  "if (-not $target) { Add-Type -AssemblyName System.Windows.Forms; $dlg = New-Object System.Windows.Forms.FolderBrowserDialog; $dlg.Description='Selecione a pasta do VODKA (vodka.exe), Vodka Continued (vodka-continued.exe) Tequila (tequila.exe), LMB (larp-launcher.exe) ou CNF 2.0 (launch.cmd)'; if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { $target = Acha $dlg.SelectedPath } }" ^
  "if (-not $target) { Write-Host '[ERRO] Pasta do jogo (VODKA, Tequila, LMB ou CNF 2.0) nao selecionada.' -ForegroundColor Red; exit 1 }" ^
  "$dst = Join-Path $target 'scripts\vicewaves_stations'; New-Item -ItemType Directory -Path $dst -Force | Out-Null;" ^
  "$src = Join-Path (Get-Location).Path 'vicewaves_stations';" ^
  "Write-Host \"Copiando pack para: $dst ...\" -ForegroundColor Cyan;" ^
  "robocopy $src $dst /E /R:1 /W:1 /NP /NFL /NDL | Out-Null;" ^
  "if ($LASTEXITCODE -ge 8) { throw \"robocopy falhou com codigo $LASTEXITCODE\" }" ^
  "$lst = Join-Path $src '_removidos.txt'; $root = [IO.Path]::GetFullPath($dst).TrimEnd('\') + '\'; $rem = 0;" ^
  "if (Test-Path -LiteralPath $lst) { foreach ($l in (Get-Content -LiteralPath $lst -Encoding UTF8)) { $r = $l.Trim(); if (-not $r -or $r.StartsWith('#') -or $r -notmatch '\.(mp3|wav|ogg|flac|m4a|aac|png|jpg|jpeg|webp)$') { continue }; $a = [IO.Path]::GetFullPath((Join-Path $dst ($r -replace '/','\'))); if ($a.StartsWith($root, [StringComparison]::OrdinalIgnoreCase) -and (Test-Path -LiteralPath $a -PathType Leaf)) { Remove-Item -LiteralPath $a -Force; $rem++ } } };" ^
  "Remove-Item -LiteralPath (Join-Path $dst '_removidos.txt') -Force -ErrorAction SilentlyContinue;" ^
  "if ($rem -gt 0) { Write-Host \"[OK] $rem arquivos antigos trocados pelas versoes novas.\" -ForegroundColor Green };" ^
  "Write-Host '[OK] Pack instalado com sucesso! Entre no jogo e aperte F3 (e L para ligar).' -ForegroundColor Green"

echo.
pause
"""


def build_pack(stations_dir: Path, dist_dir: Path, version: str) -> Path:
    if not stations_dir.is_dir():
        raise FileNotFoundError(f"Pasta de estações não encontrada: {stations_dir}")

    dist_dir.mkdir(parents=True, exist_ok=True)
    zip_name = f"ViceWaves-Pack-Completo-v{version}.zip"
    zip_path = dist_dir / zip_name
    sha_path = dist_dir / f"ViceWaves-Pack-Completo-v{version}.sha256.txt"

    if zip_path.exists():
        zip_path.unlink()

    files_to_pack: list[tuple[Path, str]] = []
    clubs_file = stations_dir / "clubs.json"
    if clubs_file.is_file():
        files_to_pack.append((clubs_file, "vicewaves_stations/clubs.json"))
    # Lista do que o pack tirou/mudou de lugar: o atualizador apaga isso na pasta do jogador.
    removed_file = REPO_ROOT / "tools" / "pack-removidos.txt"
    if removed_file.is_file():
        for line in removed_file.read_text(encoding="utf-8").splitlines():
            rel = line.strip()
            if rel and not rel.startswith("#") and (stations_dir / rel).exists():
                raise ValueError(f"pack-removidos.txt lista um arquivo que ainda existe: {rel}")
        files_to_pack.append((removed_file, "vicewaves_stations/_removidos.txt"))

    tracks_count = 0
    vinhetas_count = 0

    station_dirs = sorted(
        [d for d in stations_dir.iterdir() if d.is_dir() and not d.name.startswith(".")],
        key=lambda p: p.name.lower(),
    )
    for st_dir in station_dirs:
        for root, dirs, files in os.walk(st_dir):
            # Ignore hidden cache/preview folders if any exist inside station folders
            dirs[:] = sorted(d for d in dirs if not d.startswith("."))
            root_path = Path(root)
            for fname in sorted(files):
                if fname == ".vicewaves_state.json" or fname.startswith("."):
                    continue
                full = root_path / fname
                rel = full.relative_to(stations_dir).as_posix()
                files_to_pack.append((full, f"vicewaves_stations/{rel}"))
                ext = full.suffix.lower()
                if ext in {".mp3", ".wav", ".ogg", ".flac", ".m4a", ".aac"}:
                    if "/vinhetas/" in f"/{rel.lower()}/":
                        vinhetas_count += 1
                    else:
                        tracks_count += 1

    print(
        f"Empacotando {len(station_dirs)} estações, {tracks_count} músicas/episódios e {vinhetas_count} vinhetas...",
        flush=True,
    )

    with zipfile.ZipFile(
        zip_path, mode="w", compression=zipfile.ZIP_STORED, allowZip64=True
    ) as zf:
        zf.writestr(
            "LEIA-ME_PACK.txt",
            README_PACK.format(version=version, stations_count=len(station_dirs)).encode("utf-8"),
        )
        zf.writestr("Instalar_Pack_ViceWaves.bat", INSTALLER_BAT.encode("utf-8"))
        for src_path, arcname in files_to_pack:
            zf.write(src_path, arcname=arcname)

    # Verify central directory integrity & compute SHA-256
    with zipfile.ZipFile(zip_path, mode="r") as zf:
        infos = zf.infolist()
        if len(infos) < 400:
            raise RuntimeError(f"ZIP suspeito com poucas entradas ({len(infos)}).")
        empty_audio = [i.filename for i in infos if i.file_size == 0]
        if empty_audio:
            raise RuntimeError(f"Arquivos vazios no ZIP: {empty_audio[:5]}")

    h = hashlib.sha256()
    with zip_path.open("rb") as fh:
        while chunk := fh.read(4 * 1024 * 1024):
            h.update(chunk)
    digest = h.hexdigest()
    sha_path.write_text(f"{digest}  {zip_name}\n", encoding="ascii")

    size_bytes = zip_path.stat().st_size

    # Manifesto lido pelo atualizador. Fica em dist/ (ignorado pelo git) de proposito: o link do pack
    # NUNCA vai para o GitHub (direitos autorais das musicas) — e distribuido a parte, no Discord.
    manifest_path = dist_dir / "pack-manifest.json"
    previous: dict[str, object] = {}
    if manifest_path.is_file():
        try:
            previous = json.loads(manifest_path.read_text(encoding="utf-8"))
        except (OSError, ValueError) as exc:
            print(f"[AVISO] pack-manifest.json anterior ilegivel ({exc}); recriando sem o link.", flush=True)
    manifest = {
        "version": version,
        "name": zip_name,
        "url": previous.get("url", ""),  # preencha o link direto se o arquivo mudou de lugar
        "page": previous.get("page", ""),
        "sha256": digest,
        "size_bytes": size_bytes,
        "stations": len(station_dirs),
        "tracks": tracks_count,
        "vinhetas": vinhetas_count,
    }
    manifest_path.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    if not manifest["url"]:
        print("[AVISO] pack-manifest.json gerado SEM url: preencha o link do Drive antes de distribuir.", flush=True)
    print(f"[OK] Manifesto: {manifest_path}")
    print(f"[OK] Pack ZIP criado: {zip_path}")
    print(f"[OK] Entradas: {len(infos)} | Tamanho: {size_bytes / (1024 ** 3):.2f} GB ({size_bytes} bytes)")
    print(f"[OK] SHA256: {digest}")
    return zip_path


def main() -> int:
    parser = argparse.ArgumentParser(description="ViceWaves — Empacotador do Pack Completo")
    parser.add_argument("--version", type=str, required=True, help="Versão do pack (ex.: 0.4.6)")
    parser.add_argument("--stations-dir", type=Path, default=DEFAULT_STATIONS_DIR)
    parser.add_argument("--dist-dir", type=Path, default=DEFAULT_DIST_DIR)
    args = parser.parse_args()

    build_pack(args.stations_dir, args.dist_dir, args.version)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
