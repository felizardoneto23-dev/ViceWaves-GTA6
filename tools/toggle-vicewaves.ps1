<#
.SYNOPSIS
    Ativa ou desativa completamente o mod ViceWaves na pasta do GTA VI / VODKA.
.PARAMETER GameDir
    Caminho da pasta onde fica o vodka.exe (padrao: C:\Jogos_C\GTA_VI_Vodka).
.PARAMETER Mode
    'toggle' (padrao), 'disable' ou 'enable'.
#>
param(
    [string]$GameDir = "C:\Jogos_C\GTA_VI_Vodka",
    [ValidateSet("toggle", "disable", "enable")]
    [string]$Mode = "toggle"
)

$ErrorActionPreference = "Stop"

$vodkaProc = Get-Process -Name "vodka", "larp*" -ErrorAction SilentlyContinue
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
        Write-Host "[ViceWaves] Script Luau desativado imediatamente com o jogo aberto! Feche o VODKA e rode novamente se quiser descarregar tambem a DLL (.asi)." -ForegroundColor Yellow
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
