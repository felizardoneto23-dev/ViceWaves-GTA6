<#
.SYNOPSIS
    Atualiza o ViceWaves (mod + pack de musicas) pelo GitHub sem apagar musicas, capas ou clubs.json.
.DESCRIPTION
    1) MOD: consulta a ultima Release no GitHub, baixa o .zip e confere o SHA-256.
    2) PACK: le o pack-manifest.json (versao, link, SHA-256, tamanho) distribuido A PARTE, fora do GitHub. Se a versao do pack
       instalado (scripts\vicewaves_stations\.pack_version) for diferente, pergunta e baixa o pack
       (retomavel), confere o SHA-256 e extrai SO para scripts\vicewaves_stations\ (nunca apaga nada;
       nao sobrescreve clubs.json existente).
.EXAMPLE
    .\tools\update-vicewaves.ps1                 # mod + pack
    .\tools\update-vicewaves.ps1 -Verificar     # so mostra versoes, nao baixa nada
    .\tools\update-vicewaves.ps1 -SoPack -Sim   # so o pack, sem perguntar
    .\tools\update-vicewaves.ps1 -SemPack       # so o mod
#>
param(
    [Parameter(Mandatory = $false)]
    [string]$Target = "",

    [Parameter(Mandatory = $false)]
    [string]$Repo = "felizardoneto23-dev/ViceWaves-GTA6",

    # Teste/uso offline: manifesto do pack em arquivo local em vez do GitHub.
    [Parameter(Mandatory = $false)]
    [string]$ManifestFile = "",

    # Manifesto do pack em link https (hospedado FORA do GitHub, ex.: arquivo pequeno no Drive).
    [Parameter(Mandatory = $false)]
    [string]$ManifestUrl = "",

    [switch]$Force,
    [switch]$SemPack,
    [switch]$SoPack,
    [switch]$Verificar,
    [switch]$Sim
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if (-not $Verificar -and (Get-Process vodka -ErrorAction SilentlyContinue)) {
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
        "D:\GTA_VI_Vodka",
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
    return ""
}

$ResolvedTarget = Resolve-UpdateTarget -ExplicitTarget $Target
if ([string]::IsNullOrWhiteSpace($ResolvedTarget) -or -not (Test-Path $ResolvedTarget)) {
    Write-Host "[ERRO] Nao foi possivel encontrar a pasta do VODKA (onde fica vodka.exe)." -ForegroundColor Red
    Write-Host "Coloque Atualizar_ViceWaves.bat dentro da pasta principal do VODKA ou passe -Target." -ForegroundColor Yellow
    exit 1
}

[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

# ---------------------------------------------------------------- MOD
function Update-Mod {
    $VerFile = Join-Path $ResolvedTarget "vicewaves-version.txt"
    $LocalVer = ""
    if (Test-Path $VerFile) {
        $LocalVer = ((Get-Content -LiteralPath $VerFile -Raw) -replace '^v', '').Trim()
    }

    $ApiUrl = "https://api.github.com/repos/$Repo/releases/latest"
    Write-Host "Verificando atualizacoes do mod em github.com/$Repo ..." -ForegroundColor Cyan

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

    if ($Verificar) {
        $loc = if ($LocalVer) { "v$LocalVer" } else { "nao instalado/desconhecido" }
        Write-Host "[MOD] instalado: $loc | GitHub: v$LatestVer" -ForegroundColor Cyan
        return
    }

    if (-not $Force -and $LocalVer -eq $LatestVer) {
        Write-Host "[OK] Mod ja esta na versao mais recente (v$LatestVer)!" -ForegroundColor Green
        return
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
        $NewClubDancers = Join-Path $PayloadRoot "luau\vicewaves_club_dancers.luau"
        if (Test-Path $NewClubDancers) {
            Copy-Item -LiteralPath $NewClubDancers -Destination (Join-Path $ScriptsDir "vicewaves_club_dancers.luau") -Force
        }
        # Remove eventual script de testes/scanner de versoes antigas
        $OldTelaoScanner = Join-Path $ScriptsDir "vicewaves_telao_scanner.luau"
        if (Test-Path -LiteralPath $OldTelaoScanner) {
            Remove-Item -LiteralPath $OldTelaoScanner -Force -ErrorAction SilentlyContinue
        }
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
        $script:NovoAtualizador = if (Test-Path $NewUpdater) { Join-Path $ScriptsDir "vicewaves_updater.ps1" } else { "" }

        Write-Host ""
        Write-Host "[OK] ViceWaves (mod) atualizado para v$LatestVer!" -ForegroundColor Green
        Write-Host "[OK] Todas as suas musicas, capas, packs e baladas (clubs.json) foram preservadas." -ForegroundColor Cyan
    } finally {
        if (Test-Path $TmpRoot) {
            Remove-Item $TmpRoot -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

# ---------------------------------------------------------------- PACK
# O link do pack NUNCA fica no GitHub (direitos autorais das musicas): o manifesto e distribuido a parte
# (Discord/Drive). Procura em: -ManifestFile, -ManifestUrl, ou pack-manifest.json na pasta do jogo.
function Find-PackManifestSource {
    if (-not [string]::IsNullOrWhiteSpace($ManifestFile)) { return @{ kind = "file"; value = $ManifestFile } }
    if (-not [string]::IsNullOrWhiteSpace($ManifestUrl)) { return @{ kind = "url"; value = $ManifestUrl } }
    foreach ($cand in @((Join-Path $ResolvedTarget "pack-manifest.json"), (Join-Path $ResolvedTarget "scripts\pack-manifest.json"), (Join-Path $PSScriptRoot "pack-manifest.json"))) {
        if (Test-Path -LiteralPath $cand) { return @{ kind = "file"; value = $cand } }
    }
    return $null
}

function Get-PackManifest {
    param($Source)
    if ($Source.kind -eq "file") {
        $raw = Get-Content -LiteralPath $Source.value -Raw -Encoding UTF8
    } else {
        if ([string]$Source.value -notmatch '^https://') { throw "-ManifestUrl precisa ser https." }
        $raw = (Invoke-WebRequest -Uri $Source.value -Headers @{ "User-Agent" = "ViceWaves-Updater" } -UseBasicParsing).Content
        if ($raw -is [byte[]]) { $raw = [Text.Encoding]::UTF8.GetString($raw) }
    }
    $m = $raw | ConvertFrom-Json
    foreach ($campo in "version", "name", "url", "sha256", "size_bytes") {
        if (-not ($m.PSObject.Properties.Name -contains $campo) -or [string]::IsNullOrWhiteSpace([string]$m.$campo)) {
            throw "pack-manifest.json invalido: campo '$campo' ausente."
        }
    }
    if ($m.sha256 -notmatch '^[0-9a-fA-F]{64}$') { throw "pack-manifest.json invalido: sha256 mal formado." }
    if ([string]$m.url -notmatch '^(https://|http://(127\.0\.0\.1|localhost)[:/])') { throw "pack-manifest.json invalido: url precisa ser https." }
    return $m
}

function Update-Pack {
    Write-Host ""
    $src = Find-PackManifestSource
    if (-not $src) {
        Write-Host "[--] Pack de musicas: nenhum pack-manifest.json encontrado." -ForegroundColor Yellow
        Write-Host "     O pack e distribuido a parte (nao fica no GitHub). Pegue o pack-manifest.json no Discord," -ForegroundColor Yellow
        Write-Host "     coloque na pasta do jogo (onde fica vodka.exe) e rode de novo, ou use -ManifestUrl <link https>." -ForegroundColor Yellow
        return
    }
    Write-Host "Verificando o pack de musicas ($($src.kind): $($src.value)) ..." -ForegroundColor Cyan
    $m = Get-PackManifest -Source $src
    $PackVer = ([string]$m.version -replace '^v', '').Trim()
    $SizeGB = [math]::Round([double]$m.size_bytes / 1GB, 2)

    $StationsDir = Join-Path $ResolvedTarget "scripts\vicewaves_stations"
    $PackVerFile = Join-Path $StationsDir ".pack_version"
    $LocalPack = ""
    if (Test-Path -LiteralPath $PackVerFile) {
        $LocalPack = ((Get-Content -LiteralPath $PackVerFile -Raw) -replace '^v', '').Trim()
    }

    if ($Verificar) {
        $loc = if ($LocalPack) { "v$LocalPack" } else { "nao instalado/desconhecido" }
        Write-Host "[PACK] instalado: $loc | manifesto: v$PackVer ($SizeGB GB)" -ForegroundColor Cyan
        return
    }
    if (-not $Force -and $LocalPack -eq $PackVer) {
        Write-Host "[OK] Pack de musicas ja esta na versao v$PackVer." -ForegroundColor Green
        return
    }

    $loc = if ($LocalPack) { "v$LocalPack" } else { "nenhum" }
    Write-Host "Pack disponivel: v$PackVer ($SizeGB GB) | instalado: $loc" -ForegroundColor Yellow
    if (-not $Sim -and -not $Force) {
        $resp = Read-Host "Baixar e instalar o pack agora? Suas musicas atuais NAO serao apagadas. [S/N]"
        if ($resp -notmatch '^[sSyY]') {
            Write-Host "[--] Pack ignorado. Rode de novo quando quiser." -ForegroundColor Yellow
            return
        }
    }

    $ScriptsDir = Join-Path $ResolvedTarget "scripts"
    New-Item -ItemType Directory -Path $StationsDir -Force | Out-Null
    $Part = Join-Path $ScriptsDir ("." + [string]$m.name + ".part")

    # Download de outra versao que ficou pela metade (ex.: manifesto antigo): o link do Drive e o mesmo
    # arquivo, entao o que ja veio e aproveitado; se nao servir, o SHA-256 la embaixo descarta.
    $sobras = @(Get-ChildItem -LiteralPath $ScriptsDir -Filter ".ViceWaves-Pack-*.part" -Force -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -ne $Part } | Sort-Object LastWriteTime -Descending)
    foreach ($s in $sobras) {
        if (-not (Test-Path -LiteralPath $Part) -and $s.Length -le [int64]$m.size_bytes) {
            Move-Item -LiteralPath $s.FullName -Destination $Part
            Write-Host "Aproveitando o download anterior ($([math]::Round($s.Length / 1GB, 2)) GB ja baixados)." -ForegroundColor Cyan
        } else {
            Remove-Item -LiteralPath $s.FullName -Force -ErrorAction SilentlyContinue
        }
    }
    if ((Test-Path -LiteralPath $Part) -and (Get-Item -LiteralPath $Part).Length -gt [int64]$m.size_bytes) {
        Remove-Item -LiteralPath $Part -Force
    }

    $drive = (Get-Item -LiteralPath $ScriptsDir).PSDrive
    $needed = [double]$m.size_bytes * 2.05
    if ($drive.Free -lt $needed) {
        throw ("Espaco insuficiente em $($drive.Name):\ (precisa de ~{0} GB livres, tem {1} GB)." -f [math]::Round($needed / 1GB, 1), [math]::Round($drive.Free / 1GB, 1))
    }

    $curl = Get-Command curl.exe -ErrorAction SilentlyContinue
    if (-not $curl) { throw "curl.exe nao encontrado (Windows 10 1803+ tem). Baixe manualmente: $($m.page)" }

    $jaCompleto = (Test-Path -LiteralPath $Part) -and ((Get-Item -LiteralPath $Part).Length -eq [int64]$m.size_bytes)
    if ($jaCompleto) {
        Write-Host "Pack ja baixado por inteiro; so conferindo." -ForegroundColor Cyan
    } else {
        Write-Host "Baixando o pack (retomavel se a internet cair)..." -ForegroundColor Cyan
        & $curl.Source -L -C - --fail --retry 5 --retry-delay 3 -o $Part ([string]$m.url)
        if ($LASTEXITCODE -ne 0) { throw "Download falhou (curl codigo $LASTEXITCODE). Rode de novo para continuar de onde parou." }
    }

    $got = (Get-Item -LiteralPath $Part).Length
    if ($got -ne [int64]$m.size_bytes) {
        # O download terminou sem erro mas o tamanho nao bate: o pack no servidor e outro (manifesto velho).
        throw ("O pack no servidor nao e o mesmo do seu pack-manifest.json (v$PackVer). Seu pack-manifest.json esta desatualizado: " +
            "pegue o novo no canal #baixar-packs do Discord, coloque no lugar do antigo e rode de novo (o que ja baixou e aproveitado).")
    }
    Write-Host "Conferindo integridade (SHA-256)..." -ForegroundColor Cyan
    $hash = (Get-FileHash -LiteralPath $Part -Algorithm SHA256).Hash.ToLower()
    if ($hash -ne ([string]$m.sha256).ToLower()) {
        Remove-Item -LiteralPath $Part -Force -ErrorAction SilentlyContinue
        throw "SHA-256 nao confere ($hash). Arquivo descartado por seguranca; rode de novo."
    }
    Write-Host "[OK] Integridade verificada (SHA-256)." -ForegroundColor Green

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $root = [IO.Path]::GetFullPath($StationsDir).TrimEnd('\') + '\'
    $zip = [IO.Compression.ZipFile]::OpenRead($Part)
    $novos = 0; $iguais = 0; $mantidos = 0; $removidos = 0
    try {
        foreach ($e in $zip.Entries) {
            $nome = $e.FullName.Replace('\', '/')
            if ($nome -ieq "vicewaves_stations/_removidos.txt") {
                # Faixas que o pack tirou ou mudou de estacao: apaga so essas (audio/capa, dentro das estacoes).
                $leitor = New-Object IO.StreamReader($e.Open(), [Text.Encoding]::UTF8)
                try { $linhas = $leitor.ReadToEnd() -split "`r?`n" } finally { $leitor.Dispose() }
                foreach ($l in $linhas) {
                    $relR = $l.Trim()
                    if ($relR -eq "" -or $relR.StartsWith("#")) { continue }
                    if ($relR -notmatch '\.(mp3|wav|ogg|flac|m4a|aac|png|jpg|jpeg|webp)$') { continue }
                    $alvo = [IO.Path]::GetFullPath((Join-Path $StationsDir $relR.Replace('/', '\')))
                    if (-not $alvo.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) { continue }
                    if (Test-Path -LiteralPath $alvo -PathType Leaf) {
                        Remove-Item -LiteralPath $alvo -Force -ErrorAction SilentlyContinue
                        $removidos++
                    }
                }
                continue
            }
            if (-not $nome.StartsWith("vicewaves_stations/") -or $nome.EndsWith("/")) { continue }
            $rel = $nome.Substring("vicewaves_stations/".Length)
            $dest = [IO.Path]::GetFullPath((Join-Path $StationsDir $rel.Replace('/', '\')))
            if (-not $dest.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) { continue } # protecao contra ../
            $dir = Split-Path -Parent $dest
            if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null }
            if (Test-Path -LiteralPath $dest) {
                if ($rel -ieq "clubs.json") { $mantidos++; continue }                 # personalizacao do jogador
                if ((Get-Item -LiteralPath $dest).Length -eq $e.Length) { $iguais++; continue }
            }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($e, $dest, $true)
            $novos++
        }
    } finally {
        $zip.Dispose()
    }
    Remove-Item -LiteralPath $Part -Force -ErrorAction SilentlyContinue
    Set-Content -LiteralPath $PackVerFile -Value $PackVer -Encoding ASCII

    Write-Host ""
    Write-Host "[OK] Pack v$PackVer instalado: $novos arquivos novos/atualizados, $iguais ja existiam, $mantidos mantidos (clubs.json), $removidos antigos tirados." -ForegroundColor Green
    Write-Host "     Entre no jogo, aperte F3 e F11 para recarregar as estacoes." -ForegroundColor Cyan
}

$script:NovoAtualizador = ""
if (-not $SoPack) { Update-Mod }
if (-not $SemPack -and -not $Verificar -and $script:NovoAtualizador -and (Test-Path -LiteralPath $script:NovoAtualizador)) {
    # O mod acabou de trazer um atualizador novo: o pack e feito por ele (com as correcoes dele), nao por este.
    $argsPack = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", $script:NovoAtualizador, "-Target", $ResolvedTarget, "-SoPack")
    if ($ManifestFile) { $argsPack += @("-ManifestFile", $ManifestFile) }
    if ($ManifestUrl) { $argsPack += @("-ManifestUrl", $ManifestUrl) }
    if ($Sim) { $argsPack += "-Sim" }
    if ($Force) { $argsPack += "-Force" }
    & powershell.exe @argsPack
    exit $LASTEXITCODE
}
if (-not $SemPack) {
    try {
        Update-Pack
    } catch {
        Write-Host "[ERRO] Pack: $($_.Exception.Message)" -ForegroundColor Red
        Write-Host "       O mod ja foi tratado acima; o pack pode ser baixado manualmente pelo link do Discord." -ForegroundColor Yellow
        exit 2
    }
}
