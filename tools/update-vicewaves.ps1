<#
.SYNOPSIS
    Atualiza o ViceWaves pela ultima Release publicada no GitHub sem apagar musicas, capas ou clubs.json.
.EXAMPLE
    .\tools\update-vicewaves.ps1
    .\scripts\vicewaves_updater.ps1 -Target "C:\Jogos_C\GTA_VI_Vodka" -Force
#>
param(
    [Parameter(Mandatory = $false)]
    [string]$Target = "",

    [Parameter(Mandatory = $false)]
    [string]$Repo = "felizardoneto23-dev/ViceWaves-GTA6",

    [switch]$Force
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if (Get-Process vodka -ErrorAction SilentlyContinue) {
    Write-Host "[ERRO] O GTA VI (vodka.exe) esta aberto no momento!" -ForegroundColor Red
    Write-Host "Feche o jogo primeiro e depois abra Atualizar_ViceWaves.bat novamente." -ForegroundColor Yellow
    exit 1
}

function Resolve-UpdateTarget {
    param([string]$ExplicitTarget)

    if (-not [string]::IsNullOrWhiteSpace($ExplicitTarget)) {
        return (Resolve-Path -LiteralPath $ExplicitTarget).Path.TrimEnd('\', '/')
    }

    $scriptParent = Split-Path -Parent $PSScriptRoot
    $candidates = @(
        $scriptParent,
        (Get-Location).Path,
        "C:\Jogos_C\GTA_VI_Vodka",
        "C:\GTA_VI_Vodka",
        "C:\VODKA",
        "D:\VODKA",
        "D:\GTA_VI_Vodka"
    )
    foreach ($cand in $candidates) {
        if (-not [string]::IsNullOrWhiteSpace($cand) -and (Test-Path (Join-Path $cand "vodka.exe"))) {
            return $cand
        }
    }
    return ""
}

$ResolvedTarget = Resolve-UpdateTarget -ExplicitTarget $Target
if ([string]::IsNullOrWhiteSpace($ResolvedTarget) -or -not (Test-Path $ResolvedTarget)) {
    Write-Host "[ERRO] Nao foi possivel encontrar a pasta do VODKA (onde fica vodka.exe)." -ForegroundColor Red
    Write-Host "Coloque Atualizar_ViceWaves.bat dentro da pasta principal do VODKA ou passe -Target." -ForegroundColor Yellow
    exit 1
}

$VerFile = Join-Path $ResolvedTarget "vicewaves-version.txt"
$LocalVer = ""
if (Test-Path $VerFile) {
    $LocalVer = ((Get-Content -LiteralPath $VerFile -Raw) -replace '^v', '').Trim()
}

[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$ApiUrl = "https://api.github.com/repos/$Repo/releases/latest"
Write-Host "Verificando atualizacoes em github.com/$Repo ..." -ForegroundColor Cyan

try {
    $Release = Invoke-RestMethod -Uri $ApiUrl -Headers @{ "User-Agent" = "ViceWaves-Updater" }
} catch {
    Write-Host "[ERRO] Nao foi possivel consultar o GitHub Releases: $($_.Exception.Message)" -ForegroundColor Red
    exit 1
}

$LatestTag = [string]$Release.tag_name
$LatestVer = ($LatestTag -replace '^v', '').Trim()
if ([string]::IsNullOrWhiteSpace($LatestVer)) {
    Write-Host "[ERRO] Release encontrada sem tag de versao valida." -ForegroundColor Red
    exit 1
}

if (-not $Force -and $LocalVer -eq $LatestVer) {
    Write-Host "[OK] Voce ja esta na versao mais recente (v$LatestVer)!" -ForegroundColor Green
    exit 0
}

$ZipAsset = $Release.assets | Where-Object { $_.name -like "ViceWaves-v*-windows-x64.zip" } | Select-Object -First 1
if (-not $ZipAsset) {
    Write-Host "[ERRO] Arquivo ViceWaves-v*-windows-x64.zip nao encontrado na release v$LatestVer." -ForegroundColor Red
    exit 1
}
$ShaAsset = $Release.assets | Where-Object { $_.name -eq "SHA256SUMS.txt" } | Select-Object -First 1

$TmpRoot = Join-Path $env:TEMP ("ViceWaves_Update_" + $PID)
if (Test-Path $TmpRoot) { Remove-Item $TmpRoot -Recurse -Force }
New-Item -ItemType Directory -Path $TmpRoot -Force | Out-Null

try {
    $ZipLocal = Join-Path $TmpRoot $ZipAsset.name
    Write-Host "Baixando $($ZipAsset.name) (v$LatestVer)..." -ForegroundColor Cyan
    Invoke-WebRequest -Uri $ZipAsset.browser_download_url -OutFile $ZipLocal -Headers @{ "User-Agent" = "ViceWaves-Updater" } -UseBasicParsing

    if ($ShaAsset) {
        $ShaLocal = Join-Path $TmpRoot "SHA256SUMS.txt"
        Invoke-WebRequest -Uri $ShaAsset.browser_download_url -OutFile $ShaLocal -Headers @{ "User-Agent" = "ViceWaves-Updater" } -UseBasicParsing
        $ExpectedLine = (Get-Content -LiteralPath $ShaLocal | Where-Object { $_ -match [regex]::Escape($ZipAsset.name) } | Select-Object -First 1)
        if ($ExpectedLine) {
            $ExpectedHash = ($ExpectedLine.Trim().Split()[0]).ToLower()
            $ActualHash = (Get-FileHash -LiteralPath $ZipLocal -Algorithm SHA256).Hash.ToLower()
            if ($ActualHash -ne $ExpectedHash) {
                throw "Falha na verificacao SHA-256 ($ActualHash != $ExpectedHash). Atualizacao abortada por seguranca."
            }
            Write-Host "[OK] Integridade verificada (SHA-256)." -ForegroundColor Green
        }
    }

    $ExtractDir = Join-Path $TmpRoot "extracted"
    Expand-Archive -LiteralPath $ZipLocal -DestinationPath $ExtractDir -Force

    $PayloadRoot = $ExtractDir
    if (-not (Test-Path (Join-Path $PayloadRoot "dist\plugins\vicewaves_audio.asi"))) {
        $Inner = Get-ChildItem -Path $ExtractDir -Directory | Select-Object -First 1
        if ($Inner -and (Test-Path (Join-Path $Inner.FullName "dist\plugins\vicewaves_audio.asi"))) {
            $PayloadRoot = $Inner.FullName
        } else {
            throw "Estrutura do ZIP invalida: dist\plugins\vicewaves_audio.asi nao encontrado."
        }
    }

    $PluginsDir = Join-Path $ResolvedTarget "plugins"
    $ScriptsDir = Join-Path $ResolvedTarget "scripts"
    $LibDir = Join-Path $ScriptsDir "lib"
    New-Item -ItemType Directory -Path $PluginsDir, $ScriptsDir, $LibDir -Force | Out-Null

    Copy-Item -LiteralPath (Join-Path $PayloadRoot "dist\plugins\vicewaves_audio.asi") -Destination (Join-Path $PluginsDir "vicewaves_audio.asi") -Force
    Copy-Item -LiteralPath (Join-Path $PayloadRoot "luau\vicewaves.luau") -Destination (Join-Path $ScriptsDir "vicewaves.luau") -Force
    $NewBridge = Join-Path $PayloadRoot "luau\lib\vicewaves_bridge.luau"
    if (Test-Path $NewBridge) {
        Copy-Item -LiteralPath $NewBridge -Destination (Join-Path $LibDir "vicewaves_bridge.luau") -Force
    }
    $NewUpdater = Join-Path $PayloadRoot "tools\update-vicewaves.ps1"
    if (Test-Path $NewUpdater) {
        Copy-Item -LiteralPath $NewUpdater -Destination (Join-Path $ScriptsDir "vicewaves_updater.ps1") -Force
    }
    $NewBat = Join-Path $PayloadRoot "Atualizar_ViceWaves.bat"
    if (Test-Path $NewBat) {
        Copy-Item -LiteralPath $NewBat -Destination (Join-Path $ResolvedTarget "Atualizar_ViceWaves.bat") -Force
    }
    Set-Content -LiteralPath $VerFile -Value $LatestVer -Encoding ASCII

    Write-Host ""
    Write-Host "[OK] ViceWaves atualizado para v$LatestVer!" -ForegroundColor Green
    Write-Host "[OK] Todas as suas musicas, capas, packs e baladas (clubs.json) foram preservadas." -ForegroundColor Cyan
} finally {
    if (Test-Path $TmpRoot) {
        Remove-Item $TmpRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}
