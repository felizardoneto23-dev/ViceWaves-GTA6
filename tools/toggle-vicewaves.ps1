<#
.SYNOPSIS
    Ativa ou desativa completamente o mod ViceWaves na pasta do GTA VI (VODKA, Tequila, LMB ou CNF 2.0).
.PARAMETER GameDir
    Pasta do vodka.exe (VODKA) ou do larp-launcher.exe (LMB). Padrao: C:\Jogos_C\GTA_VI_Vodka.
.PARAMETER Mode
    'toggle' (padrao), 'disable' ou 'enable'.
#>
param(
    [string]$GameDir = "C:\Jogos_C\GTA_VI_Vodka",
    [ValidateSet("toggle", "disable", "enable")]
    [string]$Mode = "toggle"
)

$ErrorActionPreference = "Stop"

# No LMB e no CNF 2.0 os mods ficam na pasta "bin" (no CNF, dentro de cnf-xxxxxxxxxx).
$Exes = "vodka.exe", "vodka-continued.exe", "tequila.exe", "larp.exe", "larp-znver5.exe", "cnf.exe"
$Pastas = @($GameDir, (Join-Path $GameDir "bin")) + @(Get-ChildItem -LiteralPath $GameDir -Directory -Filter "cnf-*" -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime -Descending | ForEach-Object { Join-Path $_.FullName "bin" })
foreach ($p in $Pastas) {
    if (@($Exes | Where-Object { Test-Path -LiteralPath (Join-Path $p $_) }).Count -gt 0) { $GameDir = $p; break }
}

$vodkaProc = Get-Process -Name "vodka", "vodka-continued", "tequila", "larp", "larp-znver5", "cnf" -ErrorAction SilentlyContinue
$asiActive = Join-Path $GameDir "plugins\vicewaves_audio.asi"
$asiDisabledDir = Join-Path $GameDir "plugins\.disabled"
$asiDisabled = Join-Path $asiDisabledDir "vicewaves_audio.asi"

$luauActive = Join-Path $GameDir "scripts\vicewaves.luau"
$luauDisabledDir = Join-Path $GameDir "scripts\.disabled"
$luauDisabled = Join-Path $luauDisabledDir "vicewaves.luau"

$currentlyEnabled = (Test-Path $asiActive) -or (Test-Path $luauActive)
$targetEnable = switch ($Mode) {
    "enable"  { $true }
    "disable" { $false }
    default   { -not $currentlyEnabled }
}

if (-not $targetEnable) {
    New-Item -ItemType Directory -Force -Path $luauDisabledDir | Out-Null
    if (Test-Path $luauActive) {
        Move-Item -Force -Path $luauActive -Destination $luauDisabled
    }
    if ($vodkaProc) {
        Write-Host "[ViceWaves] Script Luau desativado imediatamente com o jogo aberto! Feche o jogo e rode novamente se quiser descarregar tambem a DLL (.asi)." -ForegroundColor Yellow
    } else {
        New-Item -ItemType Directory -Force -Path $asiDisabledDir | Out-Null
        if (Test-Path $asiActive) {
            Move-Item -Force -Path $asiActive -Destination $asiDisabled
        }
        Write-Host "[ViceWaves] DESATIVADO por completo (movido para plugins\.disabled e scripts\.disabled)." -ForegroundColor Yellow
    }
} else {
    if (Test-Path $luauDisabled) {
        Move-Item -Force -Path $luauDisabled -Destination $luauActive
    }
    if (-not $vodkaProc -and (Test-Path $asiDisabled)) {
        Move-Item -Force -Path $asiDisabled -Destination $asiActive
    }
    Write-Host "[ViceWaves] ATIVADO novamente! Dentro do jogo use Ctrl+F3 para ligar/desligar na hora ou F3 para abrir o painel." -ForegroundColor Green
}
