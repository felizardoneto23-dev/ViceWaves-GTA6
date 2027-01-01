<#
.SYNOPSIS
    Instala ou atualiza o mod ViceWaves em uma pasta do VODKA, do LMB (LarpMoreBetter) ou do CNF 2.0 com VISE instalado.
.EXAMPLE
    .\tools\install-vicewaves.ps1
    .\tools\install-vicewaves.ps1 -Target "C:\Jogos_C\GTA_VI_Vodka"
    .\tools\install-vicewaves.ps1 -Target "C:\Jogos_C\GTA_VI_LMB"
#>
param(
    [Parameter(Mandatory = $false)]
    [string]$Target = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if (Get-Process vodka, vodka-continued, tequila, larp, larp-znver5, cnf -ErrorAction SilentlyContinue) {
    Write-Host "[ERRO] O GTA VI esta aberto no momento!" -ForegroundColor Red
    Write-Host "Feche o jogo e tente novamente para evitar arquivos bloqueados." -ForegroundColor Yellow
    exit 1
}

# A pasta do mod e a que tem o jogo: vodka.exe (VODKA e parentes) ou larp.exe (LMB / LarpMoreBetter).
# No LMB e no CNF 2.0 (cnf.exe) o jogo, o VISE e os mods ficam em "bin"; quem aponta a pasta do larp-launcher.exe tambem acerta.
function Find-PastaDoJogo {
    param([string]$Pasta)
    if ([string]::IsNullOrWhiteSpace($Pasta)) { return "" }
    # O CNF 2.0 vem numa pasta com o numero da versao (cnf-xxxxxxxxxx\bin); a mais nova vale.
    $cnf = @(Get-ChildItem -LiteralPath $Pasta -Directory -Filter "cnf-*" -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | ForEach-Object { Join-Path $_.FullName "bin" })
    foreach ($p in @($Pasta, (Join-Path $Pasta "bin")) + $cnf) {
        foreach ($exe in "vodka.exe", "vodka-continued.exe", "tequila.exe", "larp.exe", "larp-znver5.exe", "cnf.exe") {
            if (Test-Path -LiteralPath (Join-Path $p $exe)) { return $p.TrimEnd('\', '/') }
        }
    }
    return ""
}

function Resolve-GameTarget {
    param([string]$ExplicitTarget)

    if (-not [string]::IsNullOrWhiteSpace($ExplicitTarget)) {
        $achada = Find-PastaDoJogo $ExplicitTarget
        if ($achada) { return $achada }
        return $ExplicitTarget.TrimEnd('\', '/')
    }

    $repoParent = Split-Path -Parent $PSScriptRoot
    # Extraido dentro da pasta do jogo: e nela, sem perguntar.
    $aqui = Find-PastaDoJogo (Split-Path -Parent $repoParent)
    if ($aqui) { return $aqui }

    $candidates = @(
        "C:\Jogos_C\GTA_VI_Vodka",
        "C:\Jogos_C\GTA_VI_Tequila",
        "C:\GTA_VI_Vodka",
        "C:\GTA_VI_Tequila",
        "C:\VODKA",
        "D:\VODKA",
        "D:\GTA_VI_Vodka",
        "D:\GTA_VI_Tequila",
        "C:\Games\GTA_VI_Vodka",
        # LMB (LarpMoreBetter)
        "C:\Jogos_C\GTA_VI_LMB",
        "C:\GTA_VI_LMB",
        "D:\GTA_VI_LMB",
        "C:\LMB",
        "D:\LMB",
        "C:\Games\LMB",
        # CNF 2.0
        "C:\Jogos_C\GTA_VI_CNF2",
        "C:\GTA_VI_CNF2",
        "D:\GTA_VI_CNF2",
        "C:\CNF",
        "D:\CNF",
        # Ports do mesmo motor (mesmo vodka.exe) instalados pelo Launcher do Rafa: Sherex AMD (Radeon), VODKA, VODKA RDNA
        (Join-Path $env:LOCALAPPDATA "sherex-amd"),
        (Join-Path $env:LOCALAPPDATA "vodka"),
        (Join-Path $env:LOCALAPPDATA "vodka-rdna")
    )

    $achadas = @()
    foreach ($cand in $candidates) {
        $p = Find-PastaDoJogo $cand
        if ($p -and $achadas -notcontains $p) { $achadas += $p }
    }
    if ($achadas.Count -eq 1) { return $achadas[0] }
    if ($achadas.Count -gt 1) {
        Write-Host "Encontrei o GTA VI em mais de um lugar:" -ForegroundColor Cyan
        for ($i = 0; $i -lt $achadas.Count; $i++) { Write-Host ("  {0}) {1}" -f ($i + 1), $achadas[$i]) }
        $resp = 0
        $txt = Read-Host "Em qual instalar? Digite o numero"
        if ([int]::TryParse($txt, [ref]$resp) -and $resp -ge 1 -and $resp -le $achadas.Count) { return $achadas[$resp - 1] }
        return ""
    }

    if ([Environment]::UserInteractive) {
        Add-Type -AssemblyName System.Windows.Forms
        $dlg = New-Object System.Windows.Forms.FolderBrowserDialog
        $dlg.Description = "Selecione a pasta do jogo: VODKA ou Sherex AMD (onde esta o vodka.exe), LMB (onde esta o larp-launcher.exe) ou CNF 2.0 (onde esta o launch.cmd)"
        $dlg.ShowNewFolderButton = $false
        if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
            $achada = Find-PastaDoJogo $dlg.SelectedPath
            if ($achada) { return $achada }
            return $dlg.SelectedPath
        }
    }

    return ""
}

$ResolvedTarget = Resolve-GameTarget -ExplicitTarget $Target
if ([string]::IsNullOrWhiteSpace($ResolvedTarget) -or -not (Test-Path $ResolvedTarget)) {
    Write-Host "[ERRO] Pasta do jogo (VODKA, Tequila, LMB ou CNF 2.0) nao encontrada ou selecao cancelada." -ForegroundColor Red
    Write-Host "Dica: arraste a pasta do jogo para cima do Instalar_ViceWaves.bat." -ForegroundColor Yellow
    exit 1
}

if (-not (Find-PastaDoJogo $ResolvedTarget)) {
    Write-Host "[ERRO] A pasta selecionada nao tem o jogo (vodka.exe, tequila.exe, larp.exe ou cnf.exe): $ResolvedTarget" -ForegroundColor Red
    Write-Host "Selecione a pasta principal do VODKA (onde fica vodka.exe), do LMB (onde fica larp-launcher.exe) ou do CNF 2.0 (onde fica launch.cmd)." -ForegroundColor Yellow
    exit 1
}

$ExeDoJogo = @("vodka.exe", "vodka-continued.exe", "tequila.exe", "cnf.exe", "larp.exe", "larp-znver5.exe" |
    Where-Object { Test-Path -LiteralPath (Join-Path $ResolvedTarget $_) })[0]
$EhLmb = $ExeDoJogo -like "larp*"
$EhCnf = $ExeDoJogo -eq "cnf.exe"
$Port = if ($EhLmb) { "LMB" } elseif ($EhCnf) { "CNF 2.0" } elseif ($ExeDoJogo -eq "tequila.exe") { "Tequila" } else { "VODKA" }
Write-Host "Pasta do $Port detectada: $ResolvedTarget" -ForegroundColor Cyan

if (-not (Test-Path (Join-Path $ResolvedTarget "vise_core.dll"))) {
    Write-Host "[AVISO] 'vise_core.dll' nao encontrado nesta pasta!" -ForegroundColor Yellow
    if ($EhLmb) {
        Write-Host "O ViceWaves precisa do VISE. Abra o larp-launcher.exe, entre na parte de Mods e instale o VISE por la." -ForegroundColor Yellow
        Write-Host "DEPOIS RODE ESTE INSTALADOR DE NOVO: sem isso o radio toca, mas o painel F3 nao aparece." -ForegroundColor Yellow
    } else {
        Write-Host "O ViceWaves precisa do VISE v0.5.0+ instalado na pasta do $Port (ao lado do $ExeDoJogo) para carregar no jogo." -ForegroundColor Yellow
    }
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
$VolumeSrc = Join-Path $RepoRoot "luau\vicewaves_volume.luau"
if (Test-Path $VolumeSrc) {
    Copy-Item -LiteralPath $VolumeSrc -Destination (Join-Path $ScriptsDir "vicewaves_volume.luau") -Force
}
$SmartTrunkSrc = Join-Path $RepoRoot "luau\smart_trunk.luau"
if (Test-Path $SmartTrunkSrc) {
    Copy-Item -LiteralPath $SmartTrunkSrc -Destination (Join-Path $ScriptsDir "smart_trunk.luau") -Force
    Write-Host "[OK] scripts\smart_trunk.luau (Smart Trunk 1.1.0 - requer VISE 1.0.0+)" -ForegroundColor Green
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

# 4. Garante enable_overlay = true no vise.ini. No LMB, tambem frame_gen_compat = off: no "auto" o VISE
#    nao desenha dentro do jogo e o painel F3 fica invisivel (o radio toca, o menu nao aparece).
$ViseIni = Join-Path $ResolvedTarget "vise.ini"
if (Test-Path $ViseIni) {
    $ini = [IO.File]::ReadAllText($ViseIni)
    $ajustes = @(, @("enable_overlay", "true"))
    if ($EhLmb) { $ajustes += , @("frame_gen_compat", "off") }
    foreach ($a in $ajustes) {
        $linha = "$($a[0]) = $($a[1])"
        if ($ini -match "(?m)^[ \t]*$($a[0])[ \t]*=[ \t]*$($a[1])[ \t]*\r?$") { continue }
        if ($ini -match "(?m)^[ \t]*$($a[0])[ \t]*=") {
            $ini = $ini -replace "(?m)^[ \t]*$($a[0])[ \t]*=[^\r\n]*", $linha
        } elseif ($ini -match "(?m)^[ \t]*\[vise\]") {
            $ini = ([regex]"(?m)^[ \t]*\[vise\][^\r\n]*").Replace($ini, "[vise]`r`n$linha", 1)   # dentro da secao certa
        } else {
            $ini = $ini.TrimEnd() + "`r`n$linha`r`n"
        }
        [IO.File]::WriteAllText($ViseIni, $ini, (New-Object Text.UTF8Encoding $false))   # sem BOM
        Write-Host "[OK] $linha ativado no vise.ini" -ForegroundColor Green
    }
    if ($EhLmb) { Write-Host "     No LMB o painel F3 nao funciona junto com a geracao de quadros (FG)." -ForegroundColor Yellow }
}

if ($EhCnf) {
    Write-Host "[AVISO] No CNF 2.0, capas, nomes na roda e celular dependem de uma versao do VISE que aceite esse port." -ForegroundColor Yellow
    Write-Host "        Sem ela o radio toca pelo F3, mas a roda do carro pode ficar sem as capas do mod." -ForegroundColor Yellow
}

Write-Host ""
Write-Host "ViceWaves v$VerText instalado com sucesso em: $ResolvedTarget" -ForegroundColor Cyan
Write-Host "1) Coloque suas musicas MP3/WAV em: $StationsDst" -ForegroundColor White
Write-Host "2) Abra o jogo e aperte F3 (ou LB + D-Pad Cima) para escolher a radio." -ForegroundColor Yellow
Write-Host ""
Write-Host "PARA ATUALIZAR NO FUTURO (sem perder musicas):" -ForegroundColor Green
Write-Host "  Feche o jogo e de duplo clique em  Atualizar_ViceWaves.bat" -ForegroundColor Green
Write-Host "  Ele esta em: $ResolvedTarget  (ao lado do $ExeDoJogo)" -ForegroundColor Green
