<#
.SYNOPSIS
    Instala ou atualiza o mod ViceWaves em uma pasta do VODKA / runner com VISE instalado.
.EXAMPLE
    .\tools\install-vicewaves.ps1
    .\tools\install-vicewaves.ps1 -Target "C:\Jogos_C\GTA_VI_Vodka"
#>
param(
    [Parameter(Mandatory = $false)]
    [string]$Target = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if (Get-Process vodka -ErrorAction SilentlyContinue) {
    Write-Host "[ERRO] O GTA VI (vodka.exe) esta aberto no momento!" -ForegroundColor Red
    Write-Host "Feche o jogo e tente novamente para evitar arquivos bloqueados." -ForegroundColor Yellow
    exit 1
}

function Resolve-VodkaTarget {
    param([string]$ExplicitTarget)

    if (-not [string]::IsNullOrWhiteSpace($ExplicitTarget)) {
        return $ExplicitTarget.TrimEnd('\', '/')
    }

    $repoParent = Split-Path -Parent $PSScriptRoot
    $candidates = @(
        (Split-Path -Parent $repoParent),
        "C:\Jogos_C\GTA_VI_Vodka",
        "C:\GTA_VI_Vodka",
        "C:\VODKA",
        "D:\VODKA",
        "D:\GTA_VI_Vodka",
        "C:\Games\GTA_VI_Vodka",
        # Ports do mesmo motor (mesmo vodka.exe) instalados pelo Launcher do Rafa: Sherex AMD (Radeon), VODKA, VODKA RDNA
        (Join-Path $env:LOCALAPPDATA "sherex-amd"),
        (Join-Path $env:LOCALAPPDATA "vodka"),
        (Join-Path $env:LOCALAPPDATA "vodka-rdna")
    )

    foreach ($cand in $candidates) {
        if (-not [string]::IsNullOrWhiteSpace($cand) -and (Test-Path (Join-Path $cand "vodka.exe"))) {
            return $cand
        }
    }

    if ([Environment]::UserInteractive) {
        Add-Type -AssemblyName System.Windows.Forms
        $dlg = New-Object System.Windows.Forms.FolderBrowserDialog
        $dlg.Description = "Selecione a pasta do VODKA ou do Sherex AMD (onde esta o arquivo vodka.exe)"
        $dlg.ShowNewFolderButton = $false
        if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
            return $dlg.SelectedPath
        }
    }

    return ""
}

$ResolvedTarget = Resolve-VodkaTarget -ExplicitTarget $Target
if ([string]::IsNullOrWhiteSpace($ResolvedTarget) -or -not (Test-Path $ResolvedTarget)) {
    Write-Host "[ERRO] Pasta do VODKA nao encontrada ou selecao cancelada." -ForegroundColor Red
    Write-Host "Dica: abra o terminal ou rode passando -Target `"C:\Caminho\Do\VODKA`"." -ForegroundColor Yellow
    exit 1
}

if (-not (Test-Path (Join-Path $ResolvedTarget "vodka.exe"))) {
    Write-Host "[ERRO] A pasta selecionada nao contem 'vodka.exe': $ResolvedTarget" -ForegroundColor Red
    Write-Host "Selecione a pasta principal do VODKA (a mesma onde fica vodka.exe)." -ForegroundColor Yellow
    exit 1
}

Write-Host "Pasta do VODKA detectada: $ResolvedTarget" -ForegroundColor Cyan

if (-not (Test-Path (Join-Path $ResolvedTarget "vise_core.dll"))) {
    Write-Host "[AVISO] 'vise_core.dll' nao encontrado nesta pasta!" -ForegroundColor Yellow
    Write-Host "O ViceWaves precisa do VISE v0.5.0+ instalado na pasta do VODKA para carregar no jogo." -ForegroundColor Yellow
    Write-Host ""
}

$RepoRoot = Split-Path -Parent $PSScriptRoot
$DllRelease = Join-Path $RepoRoot "audio-plugin\target\release\vicewaves_audio.dll"
$AsiPackaged = Join-Path $RepoRoot "dist\plugins\vicewaves_audio.asi"
$LuauSrc = Join-Path $RepoRoot "luau\vicewaves.luau"
$StationsSrc = Join-Path $RepoRoot "stations"
$UpdaterSrc = Join-Path $PSScriptRoot "update-vicewaves.ps1"
$UpdaterBatSrc = Join-Path $RepoRoot "Atualizar_ViceWaves.bat"
$VersionSrc = Join-Path $RepoRoot "vicewaves-version.txt"

$AudioBin = if (Test-Path $AsiPackaged) { $AsiPackaged } elseif (Test-Path $DllRelease) { $DllRelease } else {
    Write-Host "[ERRO] Binario vicewaves_audio.asi nao encontrado." -ForegroundColor Red
    Write-Host "Se voce baixou o codigo-fonte, baixe o .zip pronto em GitHub Releases (ou compile com 'cargo build --release')." -ForegroundColor Yellow
    exit 1
}

$PluginsDir = Join-Path $ResolvedTarget "plugins"
$ScriptsDir = Join-Path $ResolvedTarget "scripts"
$StationsDst = Join-Path $ScriptsDir "vicewaves_stations"
$LibDir = Join-Path $ScriptsDir "lib"

New-Item -ItemType Directory -Path $PluginsDir, $ScriptsDir, $StationsDst, $LibDir -Force | Out-Null

# 1. Instala o plugin de audio (.asi)
Copy-Item -LiteralPath $AudioBin -Destination (Join-Path $PluginsDir "vicewaves_audio.asi") -Force
Write-Host "[OK] plugins\vicewaves_audio.asi" -ForegroundColor Green

# 2. Instala o script Luau + bridge + atualizador 1-clique
Copy-Item -LiteralPath $LuauSrc -Destination (Join-Path $ScriptsDir "vicewaves.luau") -Force
$ClubDancersSrc = Join-Path $RepoRoot "luau\vicewaves_club_dancers.luau"
if (Test-Path $ClubDancersSrc) {
    Copy-Item -LiteralPath $ClubDancersSrc -Destination (Join-Path $ScriptsDir "vicewaves_club_dancers.luau") -Force
}
# Remove eventual script local de testes/scanner para nao poluir a instalacao publica
$OldTelaoScanner = Join-Path $ScriptsDir "vicewaves_telao_scanner.luau"
if (Test-Path -LiteralPath $OldTelaoScanner) {
    Remove-Item -LiteralPath $OldTelaoScanner -Force -ErrorAction SilentlyContinue
}
$BridgeSrc = Join-Path $RepoRoot "luau\lib\vicewaves_bridge.luau"
if (Test-Path $BridgeSrc) {
    Copy-Item -LiteralPath $BridgeSrc -Destination (Join-Path $LibDir "vicewaves_bridge.luau") -Force
}
Write-Host "[OK] scripts\vicewaves.luau" -ForegroundColor Green

if (Test-Path $UpdaterSrc) {
    Copy-Item -LiteralPath $UpdaterSrc -Destination (Join-Path $ScriptsDir "vicewaves_updater.ps1") -Force
}
if (Test-Path $UpdaterBatSrc) {
    Copy-Item -LiteralPath $UpdaterBatSrc -Destination (Join-Path $ResolvedTarget "Atualizar_ViceWaves.bat") -Force
}
$VerText = if (Test-Path $VersionSrc) { (Get-Content -LiteralPath $VersionSrc -Raw).Trim() } else { "0.3.0" }
Set-Content -LiteralPath (Join-Path $ResolvedTarget "vicewaves-version.txt") -Value $VerText -Encoding ASCII
Write-Host "[OK] Atualizar_ViceWaves.bat (versao v$VerText)" -ForegroundColor Green

# 3. Copia pastas de exemplo SEM sobrescrever musicas, capas, packs ou clubs.json do usuario
if (Test-Path $StationsSrc) {
    Get-ChildItem -Path $StationsSrc -Directory | ForEach-Object {
        $stName = $_.Name
        $dstFolder = Join-Path $StationsDst $stName
        New-Item -ItemType Directory -Path $dstFolder -Force | Out-Null
        Get-ChildItem -Path $_.FullName -Recurse -File | ForEach-Object {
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
    Write-Host "[OK] scripts\vicewaves_stations\ (musicas e configuracoes existentes preservadas)" -ForegroundColor Green
}

# 4. Garante enable_overlay = true no vise.ini
$ViseIni = Join-Path $ResolvedTarget "vise.ini"
if (Test-Path $ViseIni) {
    $ini = [IO.File]::ReadAllText($ViseIni)
    if ($ini -notmatch 'enable_overlay\s*=\s*true') {
        if ($ini -match 'enable_overlay\s*=\s*false') {
            $ini = $ini -replace 'enable_overlay\s*=\s*false', 'enable_overlay = true'
        } else {
            $ini = $ini.TrimEnd() + "`nenable_overlay = true`n"
        }
        [IO.File]::WriteAllText($ViseIni, $ini, (New-Object Text.UTF8Encoding $false))   # sem BOM
        Write-Host "[OK] enable_overlay = true ativado no vise.ini" -ForegroundColor Green
    }
}

Write-Host ""
Write-Host "ViceWaves v$VerText instalado com sucesso em: $ResolvedTarget" -ForegroundColor Cyan
Write-Host "1) Coloque suas musicas MP3/WAV em: $StationsDst" -ForegroundColor White
Write-Host "2) Abra o jogo e aperte F3 (ou LB + D-Pad Cima) para escolher a radio." -ForegroundColor Yellow
Write-Host ""
Write-Host "PARA ATUALIZAR NO FUTURO (sem perder musicas):" -ForegroundColor Green
Write-Host "  Feche o jogo e de duplo clique em  Atualizar_ViceWaves.bat" -ForegroundColor Green
Write-Host "  Ele esta em: $ResolvedTarget  (ao lado do vodka.exe)" -ForegroundColor Green
