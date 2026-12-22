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

$conhecidos = "anuncios", "atualizacoes", "baixar-mod", "baixar-packs", "como-instalar", "sherex-amd", "chat-geral"
$linhas = New-Object System.Collections.Generic.List[string]
$canais = @(Get-Discord "guilds/$Servidor/channels") | ForEach-Object { $_ } | Where-Object {
    $_.type -in 0, 5 -and ($conhecidos -contains $_.name -or $_.name -match 'bug|erro|suporte|ajuda|duvida|d.vida|sugest|feedback|problema')
}
foreach ($c in $canais) {
    $linhas.Add("===== #$($c.name)")
    try {
        $msgs = @(Get-Discord "channels/$($c.id)/messages?limit=$([math]::Min($PorCanal, 100))") | ForEach-Object { $_ }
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
