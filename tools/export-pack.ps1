<#
.SYNOPSIS
    Empacota uma pasta de estação do ViceWaves em um arquivo .vwpack pronto para compartilhar.
.EXAMPLE
    .\tools\export-pack.ps1 -StationDir "C:\Jogos_C\GTA_VI_Vodka\scripts\vicewaves_stations\05_Brasilidades_FM"
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$StationDir,
    [Parameter(Mandatory = $false)]
    [string]$OutFile = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$ResolvedDir = (Resolve-Path -LiteralPath $StationDir).Path
if (-not (Test-Path -LiteralPath $ResolvedDir -PathType Container)) {
    throw "Pasta da estacao nao encontrada: $StationDir"
}

$FolderName = Split-Path -Leaf $ResolvedDir
if ([string]::IsNullOrWhiteSpace($OutFile)) {
    $ParentDir = Split-Path -Parent $ResolvedDir
    $OutFile = Join-Path $ParentDir "$FolderName.vwpack"
}

$TempZip = [System.IO.Path]::ChangeExtension($OutFile, ".zip")
$Stage = Join-Path ([System.IO.Path]::GetTempPath()) ("vwpack_" + [System.Guid]::NewGuid().ToString("N"))
$StageStation = Join-Path $Stage $FolderName

try {
    New-Item -ItemType Directory -Path $StageStation -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $ResolvedDir "*") -Destination $StageStation -Recurse -Force
    Get-ChildItem -LiteralPath $StageStation -Recurse -Force -Filter ".vicewaves_state.json" -ErrorAction SilentlyContinue | Remove-Item -Force

    if (Test-Path -LiteralPath $TempZip) { Remove-Item -LiteralPath $TempZip -Force }
    if (Test-Path -LiteralPath $OutFile) { Remove-Item -LiteralPath $OutFile -Force }

    Compress-Archive -LiteralPath $StageStation -DestinationPath $TempZip -CompressionLevel Optimal
    if ($TempZip -ne $OutFile) {
        Move-Item -LiteralPath $TempZip -Destination $OutFile -Force
    }
    Write-Host "[OK] Pack criado: $OutFile" -ForegroundColor Green
    Write-Host "Para instalar, qualquer jogador so precisa jogar esse arquivo em scripts\vicewaves_stations\ e apertar F11!" -ForegroundColor Cyan
} finally {
    if (Test-Path -LiteralPath $Stage) {
        Remove-Item -LiteralPath $Stage -Recurse -Force -ErrorAction SilentlyContinue
    }
}
