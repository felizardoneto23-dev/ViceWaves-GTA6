<#
.SYNOPSIS
    Compila e empacota uma release limpa do ViceWaves pronta para publicar no GitHub / ViceMods6.
#>
param(
    [string]$Version = "0.2.0"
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

New-Item -ItemType Directory -Path (Join-Path $StageDir "dist\plugins"), (Join-Path $StageDir "luau\lib"), (Join-Path $StageDir "tools"), (Join-Path $StageDir "stations") -Force | Out-Null

Copy-Item (Join-Path $AudioDir "target\release\vicewaves_audio.dll") (Join-Path $StageDir "dist\plugins\vicewaves_audio.asi") -Force
Copy-Item (Join-Path $RepoRoot "luau\vicewaves.luau") (Join-Path $StageDir "luau\vicewaves.luau") -Force
Copy-Item (Join-Path $RepoRoot "luau\lib\vicewaves_bridge.luau") (Join-Path $StageDir "luau\lib\vicewaves_bridge.luau") -Force
Copy-Item (Join-Path $RepoRoot "tools\install-vicewaves.ps1") (Join-Path $StageDir "tools\install-vicewaves.ps1") -Force
Copy-Item (Join-Path $RepoRoot "tools\toggle-vicewaves.ps1") (Join-Path $StageDir "tools\toggle-vicewaves.ps1") -Force
Copy-Item (Join-Path $RepoRoot "tools\export-pack.ps1") (Join-Path $StageDir "tools\export-pack.ps1") -Force
Copy-Item (Join-Path $RepoRoot "README.md") (Join-Path $StageDir "README.md") -Force
Copy-Item (Join-Path $RepoRoot "LICENSE") (Join-Path $StageDir "LICENSE") -Force
Copy-Item (Join-Path $RepoRoot "THIRD_PARTY_LICENSES.md") (Join-Path $StageDir "THIRD_PARTY_LICENSES.md") -Force

$VimpSrc = Join-Path $RepoRoot "vimp-resource\vicewaves"
if (Test-Path $VimpSrc) {
    Copy-Item $VimpSrc (Join-Path $StageDir "vimp-resource\vicewaves") -Recurse -Force
}

# Copia apenas estacoes de exemplo (sem .vicewaves_state.json)
Get-ChildItem (Join-Path $RepoRoot "stations") -Directory | ForEach-Object {
    $dst = Join-Path $StageDir "stations\$($_.Name)"
    Copy-Item $_.FullName $dst -Recurse -Force
}
Get-ChildItem $StageDir -Recurse -Filter ".vicewaves_state.json" -Force -ErrorAction SilentlyContinue | Remove-Item -Force

Compress-Archive -Path $StageDir -DestinationPath $ZipPath -CompressionLevel Optimal
$hash = (Get-FileHash -Algorithm SHA256 -Path $ZipPath).Hash.ToLower()
"$hash  $StageName.zip" | Set-Content -Path $ShaPath -Encoding ASCII

Write-Host "[OK] Release pronta: $ZipPath" -ForegroundColor Green
Write-Host "[OK] SHA256: $hash" -ForegroundColor Cyan
