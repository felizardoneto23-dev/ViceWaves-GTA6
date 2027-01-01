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
# A barra de progresso do PowerShell 5.1 deixa downloads e extracoes muito mais lentos.
$ProgressPreference = "SilentlyContinue"

if (-not $Verificar -and (Get-Process vodka, vodka-continued, tequila, larp, larp-znver5, cnf -ErrorAction SilentlyContinue)) {
    Write-Host "[ERRO] O GTA VI esta aberto no momento!" -ForegroundColor Red
    Write-Host "Feche o jogo primeiro e depois abra Atualizar_ViceWaves.bat novamente." -ForegroundColor Yellow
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

function Resolve-UpdateTarget {
    param([string]$ExplicitTarget)

    if (-not [string]::IsNullOrWhiteSpace($ExplicitTarget)) {
        $dada = (Resolve-Path -LiteralPath $ExplicitTarget).Path.TrimEnd('\', '/')
        $achada = Find-PastaDoJogo $dada
        if ($achada) { return $achada }
        return $dada
    }

    $scriptParent = Split-Path -Parent $PSScriptRoot
    $candidates = @(
        $scriptParent,
        (Get-Location).Path,
        "C:\Jogos_C\GTA_VI_Vodka",
        "C:\Jogos_C\GTA_VI_Tequila",
        "C:\GTA_VI_Vodka",
        "C:\GTA_VI_Tequila",
        "C:\VODKA",
        "D:\VODKA",
        "D:\GTA_VI_Vodka",
        "D:\GTA_VI_Tequila",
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
    foreach ($cand in $candidates) {
        $achada = Find-PastaDoJogo $cand
        if ($achada) { return $achada }
    }
    return ""
}

$ResolvedTarget = Resolve-UpdateTarget -ExplicitTarget $Target
if ([string]::IsNullOrWhiteSpace($ResolvedTarget) -or -not (Test-Path $ResolvedTarget)) {
    Write-Host "[ERRO] Nao foi possivel encontrar a pasta do jogo (VODKA, Tequila, LMB ou CNF 2.0)." -ForegroundColor Red
    Write-Host "Coloque Atualizar_ViceWaves.bat ao lado do vodka.exe (VODKA) ou do larp.exe / cnf.exe (LMB e CNF 2.0, pasta bin) ou passe -Target." -ForegroundColor Yellow
    exit 1
}

if (-not (Find-PastaDoJogo $ResolvedTarget)) {
    Write-Host "[ERRO] Esta pasta nao tem o jogo (vodka.exe, tequila.exe, larp.exe ou cnf.exe): $ResolvedTarget" -ForegroundColor Red
    Write-Host "O Atualizar_ViceWaves.bat precisa ficar ao lado do vodka.exe (VODKA) ou do larp.exe / cnf.exe (LMB e CNF 2.0, pasta bin). Nada foi alterado." -ForegroundColor Yellow
    exit 1
}

[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

# Troca varios arquivos como uma coisa so: se um falhar (antivirus, arquivo em uso, disco cheio),
# os que ja tinham sido trocados voltam ao que eram e o jogador continua com a versao anterior inteira.
function Install-FileSet {
    param([array]$Itens, [string]$PastaCopia)

    New-Item -ItemType Directory -Path $PastaCopia -Force | Out-Null
    $feitos = @()
    try {
        $n = 0
        foreach ($it in $Itens) {
            $n++
            $existia = Test-Path -LiteralPath $it.Para
            $copia = Join-Path $PastaCopia ("{0}.bak" -f $n)
            if ($existia) {
                # Igual ao que ja esta la: nao mexe (inclusive no .bat que esta rodando agora).
                if ((Get-FileHash -LiteralPath $it.De).Hash -eq (Get-FileHash -LiteralPath $it.Para).Hash) { continue }
                Copy-Item -LiteralPath $it.Para -Destination $copia -Force
            }
            $feitos += @{ Para = $it.Para; Copia = $copia; Existia = $existia }
            Copy-Item -LiteralPath $it.De -Destination $it.Para -Force
        }
    } catch {
        $motivo = $_.Exception.Message
        foreach ($f in $feitos) {
            try {
                if ($f.Existia) { Copy-Item -LiteralPath $f.Copia -Destination $f.Para -Force }
                elseif (Test-Path -LiteralPath $f.Para) { Remove-Item -LiteralPath $f.Para -Force }
            } catch {
                Write-Host "[AVISO] Nao consegui desfazer: $($f.Para)" -ForegroundColor Yellow
            }
        }
        throw "Nao consegui trocar os arquivos ($motivo). A versao anterior foi restaurada."
    }
}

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
        throw "Nao foi possivel consultar o GitHub Releases: $($_.Exception.Message)"
    }

    $LatestTag = [string]$Release.tag_name
    $LatestVer = ($LatestTag -replace '^v', '').Trim()
    if ([string]::IsNullOrWhiteSpace($LatestVer)) {
        throw "Release encontrada sem tag de versao valida."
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
    # Versao local MAIOR que a do GitHub (teste/ainda nao publicada): nunca rebaixar sem pedido.
    $vLocal = $null; $vNova = $null
    if (-not $Force -and [version]::TryParse($LocalVer, [ref]$vLocal) -and [version]::TryParse($LatestVer, [ref]$vNova) -and $vLocal -gt $vNova) {
        Write-Host "[OK] A versao instalada (v$LocalVer) e mais nova que a do GitHub (v$LatestVer). Nada a fazer." -ForegroundColor Green
        Write-Host "     Para voltar a versao do GitHub mesmo assim, use -Force." -ForegroundColor Yellow
        return
    }

    $ZipAsset = $Release.assets | Where-Object { $_.name -like "ViceWaves-v*-windows-x64.zip" } | Select-Object -First 1
    if (-not $ZipAsset) {
        throw "Arquivo ViceWaves-v*-windows-x64.zip nao encontrado na release v$LatestVer."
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
            } else {
                throw "SHA256SUMS.txt nao cita $($ZipAsset.name). Atualizacao abortada por seguranca."
            }
        } else {
            Write-Host "[AVISO] A release nao traz SHA256SUMS.txt; seguindo sem conferir o arquivo." -ForegroundColor Yellow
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

        $NewUpdater = Join-Path $PayloadRoot "tools\update-vicewaves.ps1"
        $Itens = @()
        foreach ($par in @(
            @("dist\plugins\vicewaves_audio.asi", (Join-Path $PluginsDir "vicewaves_audio.asi"), $true),
            @("luau\vicewaves.luau", (Join-Path $ScriptsDir "vicewaves.luau"), $true),
            @("luau\vicewaves_club_dancers.luau", (Join-Path $ScriptsDir "vicewaves_club_dancers.luau"), $false),
            @("luau\vicewaves_volume.luau", (Join-Path $ScriptsDir "vicewaves_volume.luau"), $false),
            @("luau\smart_trunk.luau", (Join-Path $ScriptsDir "smart_trunk.luau"), $false),
            @("luau\lib\vicewaves_bridge.luau", (Join-Path $LibDir "vicewaves_bridge.luau"), $false),
            @("tools\update-vicewaves.ps1", (Join-Path $ScriptsDir "vicewaves_updater.ps1"), $false),
            @("Atualizar_ViceWaves.bat", (Join-Path $ResolvedTarget "Atualizar_ViceWaves.bat"), $false)
        )) {
            $de = Join-Path $PayloadRoot $par[0]
            if (Test-Path -LiteralPath $de) {
                $Itens += @{ De = $de; Para = $par[1] }
            } elseif ($par[2]) {
                throw "Estrutura do ZIP invalida: $($par[0]) nao encontrado."
            }
        }
        Install-FileSet -Itens $Itens -PastaCopia (Join-Path $TmpRoot "anterior")

        # Remove eventual script de testes/scanner de versoes antigas
        $OldTelaoScanner = Join-Path $ScriptsDir "vicewaves_telao_scanner.luau"
        if (Test-Path -LiteralPath $OldTelaoScanner) {
            Remove-Item -LiteralPath $OldTelaoScanner -Force -ErrorAction SilentlyContinue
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
    $lugares = @((Join-Path $ResolvedTarget "pack-manifest.json"), (Join-Path $ResolvedTarget "scripts\pack-manifest.json"), (Join-Path $PSScriptRoot "pack-manifest.json"))
    # No LMB a pasta que o jogador conhece e a do launcher, uma acima do bin.
    if ((Split-Path -Leaf $ResolvedTarget) -ieq "bin") { $lugares += (Join-Path (Split-Path -Parent $ResolvedTarget) "pack-manifest.json") }
    foreach ($cand in $lugares) {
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

# O Google Drive responde com uma pagina (sem erro) quando o limite de downloads do dia acaba.
# Se isso ficasse no .part, o proximo download continuaria por cima dela e o pack sairia estragado.
function Test-InicioZip {
    param([string]$Caminho)
    $fs = [IO.File]::OpenRead($Caminho)
    try { return ($fs.ReadByte() -eq 0x50 -and $fs.ReadByte() -eq 0x4B) } finally { $fs.Dispose() }
}

function Update-Pack {
    Write-Host ""
    $src = Find-PackManifestSource
    if (-not $src) {
        Write-Host "[--] Pack de musicas: nenhum pack-manifest.json encontrado." -ForegroundColor Yellow
        Write-Host "     O pack e distribuido a parte (nao fica no GitHub). Pegue o pack-manifest.json no Discord," -ForegroundColor Yellow
        Write-Host "     coloque na mesma pasta do Atualizar_ViceWaves.bat e rode de novo, ou use -ManifestUrl <link https>." -ForegroundColor Yellow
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

    if ((Test-Path -LiteralPath $Part) -and -not (Test-InicioZip $Part)) {
        Remove-Item -LiteralPath $Part -Force   # sobra de um download que nao era o pack
    }

    $drive = (Get-Item -LiteralPath $ScriptsDir).PSDrive
    # Falta so o que ainda nao foi baixado, mais o espaco para extrair.
    $baixado = if (Test-Path -LiteralPath $Part) { [double](Get-Item -LiteralPath $Part).Length } else { 0 }
    $needed = [double]$m.size_bytes * 2.05 - $baixado
    if ($null -ne $drive.Free -and $drive.Free -lt $needed) {
        throw ("Espaco insuficiente em $($drive.Name):\ (precisa de ~{0} GB livres, tem {1} GB)." -f [math]::Round($needed / 1GB, 1), [math]::Round($drive.Free / 1GB, 1))
    }

    $curl = Get-Command curl.exe -ErrorAction SilentlyContinue
    if (-not $curl) { throw "curl.exe nao encontrado (Windows 10 1803+ tem). Baixe o pack manualmente pelo link do Discord." }

    $jaCompleto = (Test-Path -LiteralPath $Part) -and ((Get-Item -LiteralPath $Part).Length -eq [int64]$m.size_bytes)
    if ($jaCompleto) {
        Write-Host "Pack ja baixado por inteiro; so conferindo." -ForegroundColor Cyan
    } else {
        Write-Host "Baixando o pack (retomavel se a internet cair)..." -ForegroundColor Cyan
        & $curl.Source -L -C - --fail --retry 5 --retry-delay 3 -o $Part ([string]$m.url)
        if ($LASTEXITCODE -ne 0) { throw "Download falhou (curl codigo $LASTEXITCODE). Rode de novo para continuar de onde parou." }
        if (-not (Test-InicioZip $Part)) {
            Remove-Item -LiteralPath $Part -Force
            throw "O Google Drive nao entregou o pack agora (limite de downloads do dia ou link fora do ar). Tente de novo mais tarde ou baixe pelo botao do canal #baixar-packs."
        }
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
$script:ModFalhou = $false
if (-not $SoPack) {
    try {
        Update-Mod
    } catch {
        $script:ModFalhou = $true
        Write-Host "[ERRO] Mod: $($_.Exception.Message)" -ForegroundColor Red
        Write-Host "       Nada foi perdido: o mod que voce ja tinha continua instalado. Tente de novo mais tarde." -ForegroundColor Yellow
    }
}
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
if ($script:ModFalhou) { exit 1 }
