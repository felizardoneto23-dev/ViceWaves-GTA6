<#
.SYNOPSIS
    Compila e empacota uma release limpa do ViceWaves pronta para publicar no GitHub / ViceMods6.
#>
param(
    [string]$Version = "0.4.4",
    [switch]$Publish
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$AudioDir = Join-Path $RepoRoot "audio-plugin"
$DistDir = Join-Path $RepoRoot "dist"
$StageName = "ViceWaves-v$Version-windows-x64"
$StageDir = Join-Path $DistDir $StageName
$ZipPath = Join-Path $DistDir "$StageName.zip"
$ShaPath = Join-Path $DistDir "SHA256SUMS.txt"

if ([string]::IsNullOrWhiteSpace($env:CARGO_HOME) -and (Test-Path "C:\Users\feliz\.cargo")) {
    $env:CARGO_HOME = "C:\Users\feliz\.cargo"
}
if ([string]::IsNullOrWhiteSpace($env:RUSTUP_HOME) -and (Test-Path "C:\Users\feliz\.rustup")) {
    $env:RUSTUP_HOME = "C:\Users\feliz\.rustup"
}
$CargoBin = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_HOME)) { Join-Path $env:CARGO_HOME "bin" } else { "" }
if (-not [string]::IsNullOrWhiteSpace($CargoBin) -and (Test-Path $CargoBin) -and ($env:PATH -notlike "*$CargoBin*")) {
    $env:PATH = "$CargoBin;" + $env:PATH
}

Push-Location $AudioDir
try {
    cargo test
    if ($LASTEXITCODE -ne 0) { throw "cargo test falhou" }
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release falhou" }
} finally {
    Pop-Location
}

if (Test-Path $StageDir) { Remove-Item $StageDir -Recurse -Force }
if (Test-Path $ZipPath) { Remove-Item $ZipPath -Force }
New-Item -ItemType Directory -Path $DistDir -Force | Out-Null

New-Item -ItemType Directory -Path (Join-Path $StageDir "dist\plugins"), (Join-Path $StageDir "luau\lib"), (Join-Path $StageDir "tools"), (Join-Path $StageDir "stations") -Force | Out-Null

Copy-Item (Join-Path $AudioDir "target\release\vicewaves_audio.dll") (Join-Path $StageDir "dist\plugins\vicewaves_audio.asi") -Force
Copy-Item (Join-Path $RepoRoot "luau\vicewaves.luau") (Join-Path $StageDir "luau\vicewaves.luau") -Force
if (Test-Path (Join-Path $RepoRoot "luau\lib\vicewaves_bridge.luau")) {
    Copy-Item (Join-Path $RepoRoot "luau\lib\vicewaves_bridge.luau") (Join-Path $StageDir "luau\lib\vicewaves_bridge.luau") -Force
}
Copy-Item (Join-Path $RepoRoot "tools\install-vicewaves.ps1") (Join-Path $StageDir "tools\install-vicewaves.ps1") -Force
Copy-Item (Join-Path $RepoRoot "tools\update-vicewaves.ps1") (Join-Path $StageDir "tools\update-vicewaves.ps1") -Force
Copy-Item (Join-Path $RepoRoot "tools\toggle-vicewaves.ps1") (Join-Path $StageDir "tools\toggle-vicewaves.ps1") -Force
Copy-Item (Join-Path $RepoRoot "tools\export-pack.ps1") (Join-Path $StageDir "tools\export-pack.ps1") -Force
Copy-Item (Join-Path $RepoRoot "Instalar_ViceWaves.bat") (Join-Path $StageDir "Instalar_ViceWaves.bat") -Force
Copy-Item (Join-Path $RepoRoot "Atualizar_ViceWaves.bat") (Join-Path $StageDir "Atualizar_ViceWaves.bat") -Force
Copy-Item (Join-Path $RepoRoot "README.md") (Join-Path $StageDir "README.md") -Force
Copy-Item (Join-Path $RepoRoot "LICENSE") (Join-Path $StageDir "LICENSE") -Force
Copy-Item (Join-Path $RepoRoot "THIRD_PARTY_LICENSES.md") (Join-Path $StageDir "THIRD_PARTY_LICENSES.md") -Force
Set-Content -Path (Join-Path $StageDir "vicewaves-version.txt") -Value $Version -Encoding ASCII

$VimpSrc = Join-Path $RepoRoot "vimp-resource\vicewaves"
if (Test-Path $VimpSrc) {
    Copy-Item $VimpSrc (Join-Path $StageDir "vimp-resource\vicewaves") -Recurse -Force
}

# Copia apenas estacoes de exemplo (sem .vicewaves_state.json e sem MP3s)
Get-ChildItem (Join-Path $RepoRoot "stations") -Directory | ForEach-Object {
    $dst = Join-Path $StageDir "stations\$($_.Name)"
    Copy-Item $_.FullName $dst -Recurse -Force
}
Get-ChildItem $StageDir -Recurse -Filter ".vicewaves_state.json" -Force -ErrorAction SilentlyContinue | Remove-Item -Force
Get-ChildItem $StageDir -Recurse -Filter "*.mp3" -Force -ErrorAction SilentlyContinue | Remove-Item -Force

Compress-Archive -Path $StageDir -DestinationPath $ZipPath -CompressionLevel Optimal
$hash = (Get-FileHash -Algorithm SHA256 -Path $ZipPath).Hash.ToLower()
"$hash  $StageName.zip" | Set-Content -Path $ShaPath -Encoding ASCII

Write-Host "[OK] Release pronta: $ZipPath" -ForegroundColor Green
Write-Host "[OK] SHA256: $hash" -ForegroundColor Cyan

if ($Publish) {
    $RepoSlug = "felizardoneto23-dev/ViceWaves-GTA6"
    $Tag = "v$Version"
    $NotesFile = Join-Path $DistDir "RELEASE_NOTES_$Version.md"
    $Notes = @'
# ViceWaves v__VERSION__

## Como instalar (1 clique, sem PowerShell!)
1. Baixe o arquivo **__STAGE__.zip** logo abaixo em **Assets**.
2. Extraia o `.zip` em qualquer pasta do seu PC.
3. **Feche o GTA VI (`vodka.exe`)**.
4. Dê um **duplo clique em `Instalar_ViceWaves.bat`**.

## Já tem o ViceWaves instalado?
- Se já instalou antes, basta fechar o GTA VI e dar **duplo clique em `Atualizar_ViceWaves.bat`** dentro da sua pasta do VODKA — **todas as suas músicas, capas, packs e baladas (`clubs.json`) são preservadas!**

## Novidades da v__VERSION__
- **Diretor de Vinhetas por Contexto (salto, pouso e batida):** depois de um salto de rampa o DJ espera o carro pousar (e a câmera lenta acabar) para comentar, e um pouso pesado não dispara mais vinheta de batida por engano.
- **Rotação Equilibrada por Artista (Anti-Repetição v2):** sorteio justo por artista (peso igual por artista em vez de favorecer artistas com muitas faixas), espaçamento ampliado (até 10 artistas diferentes entre repetições) e proteção cruzada entre `hits/` e faixas normais.
- **Pulo Automático de Silêncio (Intro & Outro):** detecta introduções mudas e finais longos/silenciosos sem recodificar MP3s (preservando podcasts e vinhetas).
- **Tecla `L` no `F3`, Roda Nativa Resiliente & Calibração BS.1770:** alterna o mod sem conflito com o menu do VISE, reconecta slots nativos da roda de rádios e mantém troca instantânea sem congelamentos.
- **Modo Balada 3D Sem Interrupções:** nas pistas das baladas (`ClubPA`), as músicas tocam em set contínuo sem vinhetas no meio ou entre faixas (mantendo as vinhetas contextuais normalmente no rádio do carro).
- **Anti-Repetição de Vinhetas (Shuffle-Bag + Cooldown de 7 min):** cada estação gira todas as vinhetas sem repetir (com histórico salvo entre sessões), bloqueio mínimo de 7 minutos por vinheta e maior espaçamento nas falas contextuais ao vivo.
- **Vinhetas Contextuais e Conectadas (`__<Faixa>`) + 13 Estações Base:** inclui `01_CDR_2000` até `13_Anime` (Anime FM) com suporte a estações ilimitadas no painel `F3` e na roda do carro, instalador e atualizador 1-Clique (`Instalar_ViceWaves.bat` / `Atualizar_ViceWaves.bat`) preservando músicas, capas, packs e `clubs.json`.
'@.Replace('__VERSION__', $Version).Replace('__STAGE__', $StageName)
    Set-Content -Path $NotesFile -Value $Notes -Encoding UTF8

    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $null = gh release view $Tag --repo $RepoSlug 2>$null
    $relExists = ($LASTEXITCODE -eq 0)
    $ErrorActionPreference = $prevEap
    if ($relExists) {
        gh release upload $Tag $ZipPath $ShaPath --repo $RepoSlug --clobber
        gh release edit $Tag --repo $RepoSlug --title "ViceWaves $Tag" --notes-file $NotesFile
    } else {
        gh release create $Tag $ZipPath $ShaPath --repo $RepoSlug --title "ViceWaves $Tag" --notes-file $NotesFile
    }
    if ($LASTEXITCODE -ne 0) { throw "Falha ao publicar release no GitHub." }
    Write-Host "[OK] Release $Tag publicada em https://github.com/$RepoSlug/releases/tag/$Tag" -ForegroundColor Green
}
