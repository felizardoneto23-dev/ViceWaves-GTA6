<#
.SYNOPSIS
    Instala ou atualiza o mod ViceWaves em uma pasta do VODKA / runner com VISE instalado.
.EXAMPLE
    .\tools\install-vicewaves.ps1 -Target "C:\Jogos_C\GTA_VI_Vodka"
#>
param(
    [Parameter(Mandatory = $false)]
    [string]$Target = "C:\Jogos_C\GTA_VI_Vodka"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if (Get-Process vodka -ErrorAction SilentlyContinue) {
    throw "Feche o GTA VI (vodka.exe) antes de instalar ou atualizar o ViceWaves para evitar conflito de arquivos/hot-reload."
}

$RepoRoot = Split-Path -Parent $PSScriptRoot
$DllRelease = Join-Path $RepoRoot "audio-plugin\target\release\vicewaves_audio.dll"
$AsiPackaged = Join-Path $RepoRoot "dist\plugins\vicewaves_audio.asi"
$LuauSrc = Join-Path $RepoRoot "luau\vicewaves.luau"
$StationsSrc = Join-Path $RepoRoot "stations"

if (-not (Test-Path $Target)) {
    throw "Pasta de destino nao encontrada: $Target"
}

$AudioBin = if (Test-Path $DllRelease) { $DllRelease } elseif (Test-Path $AsiPackaged) { $AsiPackaged } else {
    throw "Binario vicewaves_audio nao encontrado. Compile com 'cargo build --release' dentro de audio-plugin/."
}

$PluginsDir = Join-Path $Target "plugins"
$ScriptsDir = Join-Path $Target "scripts"
$StationsDst = Join-Path $ScriptsDir "vicewaves_stations"

New-Item -ItemType Directory -Path $PluginsDir, $ScriptsDir, $StationsDst -Force | Out-Null

# 1. Instala o plugin de audio (.asi)
Copy-Item -LiteralPath $AudioBin -Destination (Join-Path $PluginsDir "vicewaves_audio.asi") -Force
Write-Host "[OK] plugins\vicewaves_audio.asi" -ForegroundColor Green

# 2. Instala o script Luau da interface + modulo placeholder da ponte
Copy-Item -LiteralPath $LuauSrc -Destination (Join-Path $ScriptsDir "vicewaves.luau") -Force
$BridgeSrc = Join-Path $RepoRoot "luau\lib\vicewaves_bridge.luau"
if (Test-Path $BridgeSrc) {
    $LibDir = Join-Path $ScriptsDir "lib"
    New-Item -ItemType Directory -Path $LibDir -Force | Out-Null
    Copy-Item -LiteralPath $BridgeSrc -Destination (Join-Path $LibDir "vicewaves_bridge.luau") -Force
}
Write-Host "[OK] scripts\vicewaves.luau" -ForegroundColor Green

# 3. Copia pastas de exemplo SEM sobrescrever musicas ou capas do usuario
if (Test-Path $StationsSrc) {
    Get-ChildItem -Path $StationsSrc -Directory | ForEach-Object {
        $stName = $_.Name
        $dstFolder = Join-Path $StationsDst $stName
        New-Item -ItemType Directory -Path $dstFolder -Force | Out-Null
        Get-ChildItem -Path $_.FullName -Recurse -File | ForEach-Object {
            $rel = $_.FullName.Substring($_.Directory.Root.FullName.Length)
            $subRel = $_.FullName.Substring((Join-Path $StationsSrc $stName).Length).TrimStart('\')
            $outFile = Join-Path $dstFolder $subRel
            $outParent = Split-Path -Parent $outFile
            if (-not (Test-Path $outParent)) {
                New-Item -ItemType Directory -Path $outParent -Force | Out-Null
            }
            if (-not (Test-Path $outFile)) {
                Copy-Item -LiteralPath $_.FullName -Destination $outFile
            }
        }
    }
    Write-Host "[OK] scripts\vicewaves_stations\ (arquivos existentes preservados)" -ForegroundColor Green
}

# 4. Garante enable_overlay = true no vise.ini
$ViseIni = Join-Path $Target "vise.ini"
if (Test-Path $ViseIni) {
    $ini = Get-Content -LiteralPath $ViseIni -Raw
    if ($ini -notmatch 'enable_overlay\s*=\s*true') {
        if ($ini -match 'enable_overlay\s*=\s*false') {
            $ini = $ini -replace 'enable_overlay\s*=\s*false', 'enable_overlay = true'
        } else {
            $ini = $ini.TrimEnd() + "`nenable_overlay = true`n"
        }
        Set-Content -LiteralPath $ViseIni -Value $ini -Encoding UTF8
        Write-Host "[OK] enable_overlay = true ativado no vise.ini" -ForegroundColor Green
    }
}

Write-Host ""
Write-Host "ViceWaves instalado com sucesso em: $Target" -ForegroundColor Cyan
Write-Host "Coloque suas musicas/podcasts em:   $StationsDst" -ForegroundColor Cyan
Write-Host "No jogo, aperte F3 (ou LB + D-Pad Cima) para abrir a grade de estacoes!" -ForegroundColor Yellow
