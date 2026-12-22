<#
.SYNOPSIS
    Le as mensagens dos canais do servidor ViceWaves Official e salva em dist\discord_leitura.txt (so leitura, nao posta nada).
.DESCRIPTION
    O token do bot fica SO no PC do autor (%USERPROFILE%\.vicewaves\discord-bot-token.txt) e nunca vai para o arquivo gerado.
    Nomes dos membros tambem nao sao gravados: so "bot" ou "membro".
#>
param([int]$PorCanal = 100)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Servidor = "1582451138316337256"
$TokenFile = Join-Path $env:USERPROFILE ".vicewaves\discord-bot-token.txt"
if (-not (Test-Path -LiteralPath $TokenFile)) { throw "Token do bot nao encontrado em $TokenFile" }

Add-Type -AssemblyName System.Net.Http
$Http = New-Object System.Net.Http.HttpClient
$Http.DefaultRequestHeaders.Add("Authorization", "Bot " + (Get-Content -LiteralPath $TokenFile -Raw).Trim())
$Http.DefaultRequestHeaders.Add("User-Agent", "DiscordBot (https://github.com/felizardoneto23-dev/ViceWaves-GTA6, 1.0)")

function Get-Discord([string]$Rota) {
    for ($t = 1; $t -le 4; $t++) {
        $r = $Http.GetAsync("https://discord.com/api/v10/$Rota").GetAwaiter().GetResult()
        $txt = $r.Content.ReadAsStringAsync().GetAwaiter().GetResult()
        if ($r.IsSuccessStatusCode) { return ($txt | ConvertFrom-Json) }
        if ([int]$r.StatusCode -ne 429) { throw "Discord respondeu $([int]$r.StatusCode) em $Rota" }
        Start-Sleep -Seconds (2 * $t)
    }
    throw "Discord pediu para esperar demais em $Rota"
}

# Os nomes tem emoji na frente, entao vale o id conhecido ou um pedaco do nome.
$conhecidos = "1582455443912138975", "1582455447854514176", "1582455454636712088", "1582455459451895840", "1582455469283475556", "1583494274102726727", "1582455477193932910"
$nomes = 'anunc|atualiza|baixar|instalar|sherex|chat|geral|bug|erro|suporte|ajuda|vida|sugest|feedback|problema'
$linhas = New-Object System.Collections.Generic.List[string]
$todos = @(Get-Discord "guilds/$Servidor/channels") | ForEach-Object { $_ }
$linhas.Add("===== CANAIS DO SERVIDOR (tipo: nome)")
foreach ($c in $todos) { $linhas.Add("$($c.type): $($c.name)") }
$linhas.Add("")
$alvo = @($todos | Where-Object { $conhecidos -contains $_.id -or $_.name -match $nomes })
$idsAlvo = @($alvo | ForEach-Object { $_.id })
$canais = @($alvo | Where-Object { $_.type -in 0, 5 })
# Topicos e foruns abertos dentro desses canais.
try {
    $ativos = Get-Discord "guilds/$Servidor/threads/active"
    $canais += @($ativos.threads | Where-Object { $_ -and ($idsAlvo -contains $_.parent_id) })
} catch { $linhas.Add("(nao consegui ler os topicos: $($_.Exception.Message))") }
foreach ($c in $canais) {
    $linhas.Add("===== #$($c.name)")
    try {
        $msgs = @(Get-Discord "channels/$($c.id)/messages?limit=$([math]::Min($PorCanal, 100))") | ForEach-Object { $_ }
        if (-not $msgs) { $linhas.Add("(vazio, ou o bot nao tem permissao de ver o historico)") }
        foreach ($m in ($msgs | Sort-Object id)) {
            $ehBot = ($m.author.PSObject.Properties.Name -contains "bot") -and $m.author.bot
            $partes = @([string]$m.content)
            foreach ($e in @($m.embeds)) {
                foreach ($campo in "title", "description") {
                    if ($e -and $e.PSObject.Properties.Name -contains $campo) { $partes += [string]$e.$campo }
                }
                if ($e -and $e.PSObject.Properties.Name -contains "fields") { foreach ($f in $e.fields) { $partes += "$($f.name): $($f.value)" } }
            }
            foreach ($a in @($m.attachments)) { if ($a) { $partes += "[anexo: $($a.filename)]" } }
            $texto = ($partes | Where-Object { $_ }) -join "`r`n    "
            if (-not $texto) { $texto = "(sem texto visivel para o bot)" }
            $linhas.Add("[$($m.timestamp)] id=$($m.id) $(if ($ehBot) { 'bot' } else { 'membro' }): $texto")
        }
    } catch {
        $linhas.Add("(nao consegui ler: $($_.Exception.Message))")
    }
    $linhas.Add("")
}
$Saida = Join-Path (Split-Path -Parent $PSScriptRoot) "dist\discord_leitura.txt"
[IO.File]::WriteAllLines($Saida, $linhas, (New-Object Text.UTF8Encoding $false))
Write-Host "[OK] $(@($canais).Count) canais salvos em $Saida" -ForegroundColor Green
