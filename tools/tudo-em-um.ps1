<#
.SYNOPSIS
    Para o autor: le o Discord, compila e testa, instala no jogo e envia o codigo para o GitHub.
    NAO publica a release para os jogadores (isso e o build-release.ps1 -Publish, depois de testar no jogo).
#>
param(
    [string]$Version = "0.7.5",
    [string]$Jogo = "C:\Jogos_C\GTA_VI_Vodka"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
$Raiz = Split-Path -Parent $PSScriptRoot

function Passo([string]$t) { Write-Host ""; Write-Host "== $t" -ForegroundColor Cyan }

Passo "1/4 Lendo o Discord"
try { & (Join-Path $PSScriptRoot "ler-discord.ps1") } catch { Write-Host "[AVISO] $($_.Exception.Message)" -ForegroundColor Yellow }

if (Get-Process vodka -ErrorAction SilentlyContinue) { throw "O jogo esta aberto. Feche e rode de novo." }
if (-not (Test-Path -LiteralPath (Join-Path $Jogo "vodka.exe"))) { throw "vodka.exe nao encontrado em $Jogo" }

Passo "2/4 Compilando e testando (pode demorar alguns minutos)"
& (Join-Path $PSScriptRoot "build-release.ps1") -Version $Version

Passo "3/4 Instalando no jogo"
$Pronto = Join-Path $Raiz "dist\ViceWaves-v$Version-windows-x64"
$Copia = Join-Path $Jogo ("vicewaves_backup_antes_v{0}_{1}" -f $Version, (Get-Date -Format "yyyyMMdd_HHmmss"))
New-Item -ItemType Directory -Path $Copia -Force | Out-Null
$arquivos = @(
    @((Join-Path $Pronto "dist\plugins\vicewaves_audio.asi"), "plugins\vicewaves_audio.asi"),
    @((Join-Path $Raiz "luau\vicewaves.luau"), "scripts\vicewaves.luau"),
    @((Join-Path $Raiz "luau\vicewaves_telao_scanner.luau"), "scripts\vicewaves_telao_scanner.luau"),
    @((Join-Path $Raiz "tools\update-vicewaves.ps1"), "scripts\vicewaves_updater.ps1"),
    @((Join-Path $Raiz "Atualizar_ViceWaves.bat"), "Atualizar_ViceWaves.bat"),
    @((Join-Path $Pronto "vicewaves-version.txt"), "vicewaves-version.txt")
)
foreach ($a in $arquivos) {
    if (-not (Test-Path -LiteralPath $a[0])) { throw "Faltou $($a[0]); nada foi instalado." }
}
foreach ($a in $arquivos) {
    $dest = Join-Path $Jogo $a[1]
    if (Test-Path -LiteralPath $dest) { Copy-Item -LiteralPath $dest -Destination (Join-Path $Copia (Split-Path -Leaf $dest)) -Force }
}
foreach ($a in $arquivos) { Copy-Item -LiteralPath $a[0] -Destination (Join-Path $Jogo $a[1]) -Force }
Write-Host "[OK] v$Version instalada. Copia da anterior: $Copia" -ForegroundColor Green

Passo "4/4 Enviando o codigo para o GitHub"
Push-Location $Raiz
try {
    git add -u
    git add tools/ler-discord.ps1 tools/tudo-em-um.ps1 tools/Compilar_e_Enviar.bat
    git status --short
    $resp = Read-Host "Enviar estas mudancas para o GitHub (branch atual)? [S/N]"
    if ($resp -match '^[sSyY]') {
        git commit -m "fix: v$Version robustez (ao vivo, batida, roda, atualizador)"
        if ($LASTEXITCODE -ne 0) { Write-Host "[AVISO] Nada novo para registrar." -ForegroundColor Yellow }
        git push
        if ($LASTEXITCODE -ne 0) { throw "git push falhou: veja a mensagem acima. O codigo continua salvo no PC." }
        Write-Host "[OK] Codigo enviado." -ForegroundColor Green
    } else {
        Write-Host "[--] Nao enviado." -ForegroundColor Yellow
    }
} finally {
    Pop-Location
}
Write-Host ""
Write-Host "Agora teste no jogo. A versao so vai para os jogadores depois, com:" -ForegroundColor Yellow
Write-Host "  tools\build-release.ps1 -Version $Version -Publish" -ForegroundColor Yellow
