<#
.SYNOPSIS
    Posta ou edita mensagens do bot "ViceWaves Setup" no servidor ViceWaves Official.
.DESCRIPTION
    O token do bot fica SO no PC do autor, em %USERPROFILE%\.vicewaves\discord-bot-token.txt (nunca no repositorio).
    A mensagem vem de um arquivo JSON no formato da API do Discord (content, embeds...).
.EXAMPLE
    .\tools\post-discord.ps1 -Canal atualizacoes -Mensagem dist\discord_0.4.5.json -Anexo dist\pack-manifest.json
    .\tools\post-discord.ps1 -Canal baixar-packs -Mensagem dist\discord_pack_0.4.5.json -Editar 1582455536727888133
    .\tools\post-discord.ps1 -Canal anuncios -Mensagem dist\discord_0.4.5.json -Previa
#>
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("anuncios", "atualizacoes", "baixar-mod", "baixar-packs", "como-instalar", "sherex-amd", "chat-geral")]
    [string]$Canal,

    [Parameter(Mandatory = $true)]
    [string]$Mensagem,

    [string]$Anexo = "",

    [string]$Editar = "",

    [switch]$Previa
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$Canais = @{
    "anuncios"      = "1582455443912138975"
    "atualizacoes"  = "1582455447854514176"
    "baixar-mod"    = "1582455454636712088"
    "baixar-packs"  = "1582455459451895840"
    "como-instalar" = "1582455469283475556"
    "sherex-amd"    = "1583494274102726727"
    "chat-geral"    = "1582455477193932910"
}
$ChannelId = $Canais[$Canal]

$Json = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $Mensagem).Path, [Text.Encoding]::UTF8)
$null = $Json | ConvertFrom-Json   # falha cedo se o JSON estiver quebrado

if ($Previa) {
    Write-Host "[PREVIA] #$Canal ($ChannelId)" -ForegroundColor Cyan
    if ($Editar) { Write-Host "[PREVIA] editaria a mensagem $Editar" -ForegroundColor Cyan }
    if ($Anexo) { Write-Host "[PREVIA] anexo: $Anexo" -ForegroundColor Cyan }
    $Json
    exit 0
}

$TokenFile = Join-Path $env:USERPROFILE ".vicewaves\discord-bot-token.txt"
if (-not (Test-Path -LiteralPath $TokenFile)) { throw "Token nao encontrado em $TokenFile" }
$Token = (Get-Content -LiteralPath $TokenFile -Raw).Trim()

Add-Type -AssemblyName System.Net.Http
$Http = New-Object System.Net.Http.HttpClient
$Http.DefaultRequestHeaders.Add("Authorization", "Bot $Token")
$Http.DefaultRequestHeaders.Add("User-Agent", "DiscordBot (https://github.com/felizardoneto23-dev/ViceWaves-GTA6, 1.0)")

$Url = "https://discord.com/api/v10/channels/$ChannelId/messages"
$Method = [System.Net.Http.HttpMethod]::Post
if ($Editar) {
    $Url = "$Url/$Editar"
    $Method = New-Object System.Net.Http.HttpMethod "PATCH"
}

$Body = New-Object System.Net.Http.MultipartFormDataContent
$JsonPart = New-Object System.Net.Http.StringContent($Json, [Text.Encoding]::UTF8, "application/json")
$Body.Add($JsonPart, "payload_json")
if ($Anexo) {
    $Path = (Resolve-Path -LiteralPath $Anexo).Path
    $FilePart = New-Object System.Net.Http.ByteArrayContent(, [IO.File]::ReadAllBytes($Path))
    $FilePart.Headers.ContentType = [System.Net.Http.Headers.MediaTypeHeaderValue]::Parse("application/octet-stream")
    $Body.Add($FilePart, "files[0]", [IO.Path]::GetFileName($Path))
}

$Req = New-Object System.Net.Http.HttpRequestMessage($Method, $Url)
$Req.Content = $Body
$Resp = $Http.SendAsync($Req).GetAwaiter().GetResult()
$Text = $Resp.Content.ReadAsStringAsync().GetAwaiter().GetResult()
if (-not $Resp.IsSuccessStatusCode) {
    throw "Discord recusou ($([int]$Resp.StatusCode)): $Text"
}
$Msg = $Text | ConvertFrom-Json
Write-Host "[OK] Mensagem $($Msg.id) em #$Canal" -ForegroundColor Green
Write-Host "     https://discord.com/channels/1582451138316337256/$ChannelId/$($Msg.id)" -ForegroundColor Cyan
