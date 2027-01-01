<#
.SYNOPSIS
    Imita o PC de um jogador na versao publicada e confere instalador, atualizador e pack.
    Roda no GitHub Actions antes de publicar. Usa uma pasta temporaria; nao mexe no jogo.
#>
param([Parameter(Mandatory = $true)][string]$Version)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Raiz = Split-Path -Parent $PSScriptRoot
$ZipNome = "ViceWaves-v$Version-windows-x64.zip"
$ZipNovo = Join-Path $Raiz "dist\$ZipNome"
$ShaNovo = Join-Path $Raiz "dist\SHA256SUMS.txt"
$T = Join-Path ([IO.Path]::GetTempPath()) ("vw teste " + $PID)
$Jogo = Join-Path $T "GTA VI Vodka"
$Falhas = 0
function Ok([string]$nome, [bool]$cond) {
    if ($cond) { Write-Host "[PASSOU] $nome" -ForegroundColor Green } else { Write-Host "[FALHOU] $nome" -ForegroundColor Red; $script:Falhas++ }
}
function Hash([string]$p) { (Get-FileHash -LiteralPath $p).Hash }
function Versao { (Get-Content -LiteralPath (Join-Path $Jogo "vicewaves-version.txt") -Raw).Trim() }

New-Item -ItemType Directory -Path $T -Force | Out-Null
Expand-Archive -LiteralPath $ZipNovo -DestinationPath (Join-Path $T "novo") -Force
$Novo = (Get-ChildItem (Join-Path $T "novo") -Directory | Select-Object -First 1).FullName

# Versao que os jogadores tem hoje
$Api = @{ "User-Agent" = "ViceWaves-Teste" }
if ($env:GH_TOKEN) { $Api["Authorization"] = "Bearer $env:GH_TOKEN" }
$Rel = Microsoft.PowerShell.Utility\Invoke-RestMethod -Uri "https://api.github.com/repos/felizardoneto23-dev/ViceWaves-GTA6/releases/latest" -Headers $Api
$VelhaVer = ([string]$Rel.tag_name) -replace '^v', ''
$As = $Rel.assets | Where-Object { $_.name -like "ViceWaves-v*-windows-x64.zip" } | Select-Object -First 1
Microsoft.PowerShell.Utility\Invoke-WebRequest -Uri $As.browser_download_url -OutFile (Join-Path $T "velho.zip") -UseBasicParsing
Expand-Archive -LiteralPath (Join-Path $T "velho.zip") -DestinationPath (Join-Path $T "velho") -Force
$Velho = (Get-ChildItem (Join-Path $T "velho") -Directory | Select-Object -First 1).FullName
Write-Host "Publicada hoje: v$VelhaVer | testando: v$Version"

function Novo-Jogo([string]$DePasta) {
    if (Test-Path -LiteralPath $Jogo) { Remove-Item -LiteralPath $Jogo -Recurse -Force }
    $st = Join-Path $Jogo "scripts\vicewaves_stations\01_CDR_2000"
    New-Item -ItemType Directory -Path $st -Force | Out-Null
    Set-Content (Join-Path $Jogo "vodka.exe") "x"; Set-Content (Join-Path $Jogo "vise_core.dll") "x"
    Set-Content (Join-Path $Jogo "vise.ini") "[vise]`r`nenable_overlay = false" -Encoding ASCII
    Set-Content (Join-Path $st "minha.mp3") "musica do jogador"
    Set-Content (Join-Path $Jogo "scripts\vicewaves_stations\clubs.json") '{"meu":1}'
    & (Join-Path $DePasta "tools\install-vicewaves.ps1") -Target $Jogo | Out-Null
}
function Do-Jogador-Intacto {
    ((Get-Content (Join-Path $Jogo "scripts\vicewaves_stations\01_CDR_2000\minha.mp3")) -eq "musica do jogador") -and
    ((Get-Content (Join-Path $Jogo "scripts\vicewaves_stations\clubs.json")) -eq '{"meu":1}')
}

# GitHub de mentira: entrega o zip que acabou de ser compilado como se ja estivesse publicado.
$global:VwFonteZip = $ZipNovo
$global:VwVerFalsa = $Version
$global:VwZipNome = $ZipNome
$global:VwShaNovo = $ShaNovo
function Invoke-RestMethod { param($Uri, $Headers)
    [pscustomobject]@{ tag_name = "v$global:VwVerFalsa"; assets = @(
        [pscustomobject]@{ name = $global:VwZipNome; browser_download_url = "zip" }, [pscustomobject]@{ name = "SHA256SUMS.txt"; browser_download_url = "sha" }) }
}
function Invoke-WebRequest { param($Uri, $OutFile, $Headers, [switch]$UseBasicParsing)
    if ($Uri -eq "zip") { Copy-Item -LiteralPath $global:VwFonteZip -Destination $OutFile } else { Copy-Item -LiteralPath $global:VwShaNovo -Destination $OutFile }
}
$Updater = Join-Path $Jogo "scripts\vicewaves_updater.ps1"
$NovoUpdater = Join-Path $Novo "tools\update-vicewaves.ps1"

Write-Host "`n== Arquivos do zip"
Ok "o .bat tem os mesmos bytes do que os jogadores ja tem" ((Hash (Join-Path $Novo "Atualizar_ViceWaves.bat")) -eq (Hash (Join-Path $Velho "Atualizar_ViceWaves.bat")))
foreach ($f in Get-ChildItem $Novo -Recurse -Filter *.ps1) {
    $erros = $null; [void][Management.Automation.Language.Parser]::ParseFile($f.FullName, [ref]$null, [ref]$erros)
    Ok "sintaxe de $($f.Name)" (@($erros).Count -eq 0)
}

Write-Host "`n== Jogador da v$VelhaVer atualiza com o atualizador antigo dele"
Novo-Jogo $Velho
Ok "instalou a v$VelhaVer" ((Versao) -eq $VelhaVer)
& $Updater -Target "$Jogo\." -SemPack
Ok "ficou na v$Version" ((Versao) -eq $Version)
Ok "plugin novo" ((Hash (Join-Path $Jogo "plugins\vicewaves_audio.asi")) -eq (Hash (Join-Path $Novo "dist\plugins\vicewaves_audio.asi")))
Ok "script novo" ((Hash (Join-Path $Jogo "scripts\vicewaves.luau")) -eq (Hash (Join-Path $Novo "luau\vicewaves.luau")))
Ok "atualizador novo" ((Hash $Updater) -eq (Hash $NovoUpdater))
Ok "musicas e clubs.json intactos" (Do-Jogador-Intacto)

Write-Host "`n== Atualizador novo"
$saida = (& $Updater -Target "$Jogo\." -SemPack 6>&1 | Out-String)
Ok "avisa que ja esta atualizado" ($saida -match "ja esta na versao mais recente")
Set-Content (Join-Path $Jogo "vicewaves-version.txt") "99.0.0"
$saida = (& $Updater -Target "$Jogo\." -SemPack 6>&1 | Out-String)
Ok "nao rebaixa versao mais nova" (($saida -match "mais nova") -and (Versao) -eq "99.0.0")

Novo-Jogo $Velho
Copy-Item $NovoUpdater $Updater -Force
$asi = Join-Path $Jogo "plugins\vicewaves_audio.asi"; $lua = Join-Path $Jogo "scripts\vicewaves.luau"
$h1 = Hash $asi; $h2 = Hash $lua
$trava = [IO.File]::Open($lua, "Open", "Read", "Read")
try { $saida = (& $Updater -Target "$Jogo\." -SemPack 6>&1 | Out-String) } finally { $trava.Dispose() }
Ok "arquivo preso: sai com erro e avisa" (($LASTEXITCODE -eq 1) -and ($saida -match "versao anterior foi restaurada"))
Ok "arquivo preso: volta tudo para a v$VelhaVer" (((Hash $asi) -eq $h1) -and ((Hash $lua) -eq $h2) -and (Versao) -eq $VelhaVer)
$global:VwFonteZip = Join-Path $T "velho.zip"
$saida = (& $Updater -Target "$Jogo\." -SemPack 6>&1 | Out-String)
Ok "zip diferente do SHA-256: recusa e nao troca nada" (($LASTEXITCODE -eq 1) -and ($saida -match "verificacao SHA-256") -and (Versao) -eq $VelhaVer)
$global:VwFonteZip = $ZipNovo
$vazia = Join-Path $T "vazia"; New-Item -ItemType Directory $vazia | Out-Null
& $NovoUpdater -Target $vazia -SemPack
Ok "pasta sem o jogo: recusa" (($LASTEXITCODE -eq 1) -and -not (Get-ChildItem $vazia))

Write-Host "`n== Instalador"
Novo-Jogo $Novo
Ok "instala do zero e preserva o que e do jogador" (((Versao) -eq $Version) -and (Do-Jogador-Intacto))
$ini = [IO.File]::ReadAllBytes((Join-Path $Jogo "vise.ini"))
Ok "vise.ini ligado e sem marca invisivel" (($ini[0] -eq 0x5B) -and ([Text.Encoding]::ASCII.GetString($ini) -match "enable_overlay = true"))

Write-Host "`n== LMB (LarpMoreBetter): tudo fica na pasta bin"
$Lmb = Join-Path $T "GTA VI LMB"; $Bin = Join-Path $Lmb "bin"
New-Item -ItemType Directory -Path $Bin -Force | Out-Null
Set-Content (Join-Path $Lmb "larp-launcher.exe") "x"; Set-Content (Join-Path $Bin "larp.exe") "x"; Set-Content (Join-Path $Bin "vise_core.dll") "x"
Set-Content (Join-Path $Bin "vise.ini") "[vise]`r`nframe_gen_compat = auto`r`n`r`n[luau]`r`nmax_scripts = 32" -Encoding ASCII
$InstNovo = Join-Path $Novo "tools\install-vicewaves.ps1"
$saida = (& $InstNovo -Target $Lmb 6>&1 | Out-String)
$VerLmb = Join-Path $Bin "vicewaves-version.txt"
Ok "aponta a pasta do launcher e instala no bin" ((Test-Path (Join-Path $Bin "plugins\vicewaves_audio.asi")) -and (Test-Path (Join-Path $Bin "scripts\vicewaves.luau")) -and (Test-Path (Join-Path $Bin "Atualizar_ViceWaves.bat")))
Ok "nao deixa nada solto na pasta do launcher" (@(Get-ChildItem $Lmb).Count -eq 2)
$ini = [IO.File]::ReadAllText((Join-Path $Bin "vise.ini"))
Ok "painel F3 ligado, dentro da secao [vise]" (($ini -match "frame_gen_compat = off") -and ($ini -notmatch "= auto") -and ($ini.IndexOf("enable_overlay = true") -gt 0) -and ($ini.IndexOf("enable_overlay = true") -lt $ini.IndexOf("[luau]")))
& $InstNovo -Target $Bin | Out-Null
Ok "instalar de novo apontando o bin nao muda nem repete o vise.ini" ([IO.File]::ReadAllText((Join-Path $Bin "vise.ini")) -eq $ini)
$UpLmb = Join-Path $Bin "scripts\vicewaves_updater.ps1"
Set-Content $VerLmb "0.0.1"; Set-Content (Join-Path $Bin "scripts\vicewaves.luau") "velho"
& $UpLmb -Target "$Bin\." -SemPack | Out-Null
Ok "atualiza pelo bat do bin" (((Get-Content $VerLmb -Raw).Trim() -eq $Version) -and (Hash (Join-Path $Bin "scripts\vicewaves.luau")) -eq (Hash (Join-Path $Novo "luau\vicewaves.luau")))
Set-Content $VerLmb "0.0.1"
& $UpLmb -Target $Lmb -SemPack | Out-Null
Ok "atualiza apontando a pasta do launcher" (((Get-Content $VerLmb -Raw).Trim() -eq $Version) -and @(Get-ChildItem $Lmb).Count -eq 2)
& (Join-Path $Novo "tools\toggle-vicewaves.ps1") -GameDir $Lmb -Mode disable | Out-Null
$desl = -not (Test-Path (Join-Path $Bin "scripts\vicewaves.luau"))
& (Join-Path $Novo "tools\toggle-vicewaves.ps1") -GameDir $Lmb -Mode enable | Out-Null
Ok "liga e desliga no LMB" ($desl -and (Test-Path (Join-Path $Bin "scripts\vicewaves.luau")))
Ok "VODKA nao ganha o ajuste do LMB" ([IO.File]::ReadAllText((Join-Path $Jogo "vise.ini")) -notmatch "frame_gen_compat")

Write-Host "`n== CNF 2.0: pasta cnf-<versao>\bin"
$Cnf = Join-Path $T "GTA VI CNF2"; $CnfBin = Join-Path $Cnf "cnf-abc123\bin"
New-Item -ItemType Directory -Path $CnfBin -Force | Out-Null
Set-Content (Join-Path $CnfBin "cnf.exe") "x"; Set-Content (Join-Path $CnfBin "vise_core.dll") "x"
Set-Content (Join-Path $CnfBin "vise.ini") "[vise]`r`nenable_overlay = false`r`nframe_gen_compat = auto" -Encoding ASCII
$saida = (& $InstNovo -Target $Cnf 6>&1 | Out-String)
$VerCnf = Join-Path $CnfBin "vicewaves-version.txt"
Ok "CNF: acha o bin e instala la" ((Test-Path (Join-Path $CnfBin "plugins\vicewaves_audio.asi")) -and (Test-Path (Join-Path $CnfBin "scripts\vicewaves.luau")) -and ($saida -match "CNF 2.0 detectada") -and @(Get-ChildItem $Cnf).Count -eq 1)
$ini = [IO.File]::ReadAllText((Join-Path $CnfBin "vise.ini"))
Ok "CNF: liga o painel e nao ganha o ajuste do LMB" (($ini -match "enable_overlay = true") -and ($ini -match "frame_gen_compat = auto"))
& (Join-Path $Novo "tools\toggle-vicewaves.ps1") -GameDir $Cnf -Mode disable | Out-Null
$desl = -not (Test-Path (Join-Path $CnfBin "scripts\vicewaves.luau"))
& (Join-Path $Novo "tools\toggle-vicewaves.ps1") -GameDir $Cnf -Mode enable | Out-Null
Ok "CNF: liga e desliga" ($desl -and (Test-Path (Join-Path $CnfBin "scripts\vicewaves.luau")))
Set-Content $VerCnf "0.0.1"
& (Join-Path $CnfBin "scripts\vicewaves_updater.ps1") -Target $Cnf -SemPack | Out-Null
Ok "CNF: atualiza apontando a pasta de fora" ((Get-Content $VerCnf -Raw).Trim() -eq $Version)

Write-Host "`n== Pack de musicas"
$P = Join-Path $T "pack"; $PS1 = Join-Path $P "vicewaves_stations\01_CDR_2000"
New-Item -ItemType Directory -Path $PS1 -Force | Out-Null
$bytes = New-Object byte[] 3000000; (New-Object Random 7).NextBytes($bytes)
[IO.File]::WriteAllBytes((Join-Path $PS1 "nova.mp3"), $bytes)
Set-Content (Join-Path $P "vicewaves_stations\clubs.json") '{"do_pack":1}'
Set-Content (Join-Path $P "vicewaves_stations\_removidos.txt") "# lista`r`n01_CDR_2000/velha.mp3`r`n../../../fora.mp3"
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$PackZip = Join-Path $T "pack.zip"
$z = [IO.Compression.ZipFile]::Open($PackZip, "Create")
foreach ($f in Get-ChildItem $P -Recurse -File) {
    [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($z, $f.FullName, $f.FullName.Substring($P.Length + 1).Replace('\', '/'))
}
$z.Dispose()
$srv = Join-Path $T "srv.py"
Set-Content $srv -Encoding ASCII -Value @'
import http.server, sys, re
data = open(sys.argv[1], 'rb').read()
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        if self.path == '/cota':
            b = b'<html>Quota exceeded</html>'; self.send_response(200); self.send_header('Content-Length', str(len(b))); self.end_headers(); self.wfile.write(b); return
        m = re.match(r'bytes=(\d+)-', self.headers.get('Range') or ''); i = int(m.group(1)) if m else 0
        self.send_response(206 if m else 200)
        if m: self.send_header('Content-Range', 'bytes %d-%d/%d' % (i, len(data) - 1, len(data)))
        self.send_header('Content-Length', str(len(data) - i)); self.end_headers(); self.wfile.write(data[i:])
http.server.HTTPServer(('127.0.0.1', 8765), H).serve_forever()
'@
$proc = Start-Process python -ArgumentList "`"$srv`"", "`"$PackZip`"" -PassThru -WindowStyle Hidden
try {
    Start-Sleep -Seconds 3
    $man = Join-Path $Jogo "pack-manifest.json"
    function Manifesto([string]$rota, [string]$sha) {
        @{ version = "7.7.7"; name = "ViceWaves-Pack-Completo-v7.7.7.zip"; url = "http://127.0.0.1:8765/$rota"; sha256 = $sha; size_bytes = (Get-Item $PackZip).Length } | ConvertTo-Json | Set-Content $man -Encoding UTF8
    }
    $shaPack = (Hash $PackZip).ToLower()
    $parte = Join-Path $Jogo "scripts\.ViceWaves-Pack-Completo-v7.7.7.zip.part"
    $marca = Join-Path $Jogo "scripts\vicewaves_stations\.pack_version"
    $stJogo = Join-Path $Jogo "scripts\vicewaves_stations\01_CDR_2000"

    Manifesto "cota" $shaPack
    & $Updater -Target "$Jogo\." -SoPack -Sim
    Ok "Drive no limite: avisa e nao guarda lixo" (($LASTEXITCODE -eq 2) -and -not (Test-Path -LiteralPath $parte) -and -not (Test-Path -LiteralPath $marca))

    Manifesto "pack" ("0" * 64)
    & $Updater -Target "$Jogo\." -SoPack -Sim
    Ok "pack corrompido: recusa" (($LASTEXITCODE -eq 2) -and -not (Test-Path -LiteralPath $marca))

    Manifesto "pack" $shaPack
    $tudo = [IO.File]::ReadAllBytes($PackZip); $metade = New-Object byte[] 1000000; [Array]::Copy($tudo, $metade, 1000000)
    [IO.File]::WriteAllBytes($parte, $metade)
    Set-Content (Join-Path $stJogo "velha.mp3") "antiga"; Set-Content (Join-Path $T "fora.mp3") "fora"
    & $Updater -Target "$Jogo\." -SoPack -Sim
    Ok "continua o download pela metade e instala" ((Test-Path -LiteralPath $marca) -and (Hash (Join-Path $stJogo "nova.mp3")) -eq (Hash (Join-Path $PS1 "nova.mp3")))
    Ok "tira a musica antiga do pack" (-not (Test-Path (Join-Path $stJogo "velha.mp3")))
    Ok "nao apaga nada fora da pasta das radios" (Test-Path (Join-Path $T "fora.mp3"))
    Ok "musicas e clubs.json do jogador intactos" (Do-Jogador-Intacto)
    $saida = (& $Updater -Target "$Jogo\." -SoPack -Sim 6>&1 | Out-String)
    Ok "avisa que o pack ja esta atualizado" ($saida -match "ja esta na versao v7.7.7")

    Novo-Jogo $Velho; Manifesto "pack" $shaPack
    & $Updater -Target "$Jogo\." -Sim
    Ok "atualizador antigo faz mod e pack de uma vez" (((Versao) -eq $Version) -and (Test-Path -LiteralPath $marca) -and (Do-Jogador-Intacto))
} finally { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }

Write-Host "`n== Instalar_Pack_ViceWaves.bat (o jeito manual)"
Novo-Jogo $Novo
$man2 = Join-Path $Jogo "Pack"; Copy-Item $P $man2 -Recurse
$py = [IO.File]::ReadAllText((Join-Path $Raiz "tools\build-pack.py")).Replace("`r`n", "`n")
$ini1 = $py.IndexOf('INSTALLER_BAT = r"""') + 20; $fim1 = $py.IndexOf('"""', $ini1)
[IO.File]::WriteAllText((Join-Path $man2 "Instalar_Pack_ViceWaves.bat"), $py.Substring($ini1, $fim1 - $ini1), (New-Object Text.UTF8Encoding $false))
$r = "" | cmd /c "`"$(Join-Path $man2 'Instalar_Pack_ViceWaves.bat')`""
$r | Out-Host
Ok "instala o pack na mao" (Test-Path (Join-Path $Jogo "scripts\vicewaves_stations\01_CDR_2000\nova.mp3"))
$man3 = Join-Path $Lmb "Pack"; Copy-Item $man2 $man3 -Recurse
$r = "" | cmd /c "`"$(Join-Path $man3 'Instalar_Pack_ViceWaves.bat')`""
$r | Out-Host
Ok "instala o pack na mao no LMB" (Test-Path (Join-Path $Bin "scripts\vicewaves_stations\01_CDR_2000\nova.mp3"))

Remove-Item -LiteralPath $T -Recurse -Force -ErrorAction SilentlyContinue
if ($Falhas -gt 0) { throw "$Falhas teste(s) falharam" }
Write-Host "`nTodos os testes do atualizador passaram." -ForegroundColor Green
exit 0
