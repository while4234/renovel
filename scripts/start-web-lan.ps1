[CmdletBinding()]
param(
    [ValidateSet('Start', 'Stop', 'Status')]
    [string]$Action = 'Start',
    [int]$UiPort = 5173,
    [int]$ApiPort = 4317,
    [string]$DataDirectory = ''
)

$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
$stateDirectory = Join-Path $projectRoot '.codex'
$stateFile = Join-Path $stateDirectory 'web-lan-state.json'
$logDirectory = Join-Path $stateDirectory 'web-lan-logs'

function Get-LanAddress {
    $address = Get-NetIPAddress -AddressFamily IPv4 -AddressState Preferred |
        Where-Object {
            $_.IPAddress -notmatch '^(127\.|169\.254\.|198\.18\.|172\.29\.)' -and
            $_.PrefixOrigin -in @('Dhcp', 'Manual')
        } |
        Sort-Object @{ Expression = { if ($_.InterfaceAlias -match 'WLAN|Wi-Fi|Ethernet') { 0 } else { 1 } } }, InterfaceIndex |
        Select-Object -First 1 -ExpandProperty IPAddress
    if (!$address) {
        throw 'No preferred LAN IPv4 address was found. Connect this computer to the same network as the phone and retry.'
    }
    return $address
}

function Get-OwnedProcess($record) {
    $process = Get-Process -Id $record.Id -ErrorAction SilentlyContinue
    if ($process -and $process.Path -eq $record.Path) {
        return $process
    }
    return $null
}

function Stop-OwnedProcess($record) {
    $process = Get-OwnedProcess $record
    if ($process) {
        Stop-Process -InputObject $process -ErrorAction SilentlyContinue
        $process.WaitForExit(10000) | Out-Null
    }
}

if (!(Test-Path -LiteralPath $stateDirectory)) {
    New-Item -ItemType Directory -Force -Path $stateDirectory | Out-Null
}

if ($Action -eq 'Status') {
    if (!(Test-Path -LiteralPath $stateFile)) {
        [PSCustomObject]@{ Running = $false } | ConvertTo-Json
        return
    }
    $state = Get-Content -LiteralPath $stateFile -Raw | ConvertFrom-Json
    [PSCustomObject]@{
        Running = [bool](Get-OwnedProcess $state.Api) -and [bool](Get-OwnedProcess $state.Ui)
        Url = $state.Url
        LanAddress = $state.LanAddress
        Api = [bool](Get-OwnedProcess $state.Api)
        Ui = [bool](Get-OwnedProcess $state.Ui)
    } | ConvertTo-Json
    return
}

if ($Action -eq 'Stop') {
    if (Test-Path -LiteralPath $stateFile) {
        $state = Get-Content -LiteralPath $stateFile -Raw | ConvertFrom-Json
        Stop-OwnedProcess $state.Ui
        Stop-OwnedProcess $state.Api
        Remove-Item -LiteralPath $stateFile -Force
    }
    Write-Output 'LAN Web processes stopped; persistent data retained.'
    return
}

if (Test-Path -LiteralPath $stateFile) {
    $existing = Get-Content -LiteralPath $stateFile -Raw | ConvertFrom-Json
    if ((Get-OwnedProcess $existing.Api) -or (Get-OwnedProcess $existing.Ui)) {
        throw 'The LAN Web profile is already running. Use -Action Status or -Action Stop first.'
    }
    Remove-Item -LiteralPath $stateFile -Force
}

$lanAddress = Get-LanAddress
$url = "http://$lanAddress`:$UiPort"
$dataDirectory = if ($DataDirectory) { $DataDirectory } else { Join-Path $projectRoot '.renovel-data\lan-web' }
$serverBinary = Join-Path $projectRoot 'target\release\renovel-server.exe'
if (!(Test-Path -LiteralPath $serverBinary)) {
    throw "Missing $serverBinary. Run npm.cmd run build:rust first."
}
$npm = (Get-Command npm.cmd -ErrorAction Stop).Source
New-Item -ItemType Directory -Force -Path $dataDirectory, $logDirectory | Out-Null

$env:RENOVEL_BIND = "127.0.0.1:$ApiPort"
$env:RENOVEL_ALLOWED_ORIGIN = $url
$env:RENOVEL_DATA_DIR = (Resolve-Path -LiteralPath $dataDirectory).Path
$env:RENOVEL_ALLOW_REMOTE_BIND = 'false'

$api = Start-Process -FilePath $serverBinary -WorkingDirectory $projectRoot -WindowStyle Hidden -PassThru `
    -RedirectStandardOutput (Join-Path $logDirectory 'api.stdout.log') `
    -RedirectStandardError (Join-Path $logDirectory 'api.stderr.log')
$ui = Start-Process -FilePath $npm -WorkingDirectory (Join-Path $projectRoot 'apps\ui') -WindowStyle Hidden -PassThru `
    -ArgumentList @('run', 'dev', '--', '--host', '0.0.0.0', '--port', "$UiPort") `
    -RedirectStandardOutput (Join-Path $logDirectory 'ui.stdout.log') `
    -RedirectStandardError (Join-Path $logDirectory 'ui.stderr.log')

[PSCustomObject]@{
    LanAddress = $lanAddress
    Url = $url
    Api = [PSCustomObject]@{ Id = $api.Id; Path = $api.Path }
    Ui = [PSCustomObject]@{ Id = $ui.Id; Path = $ui.Path }
    StartedAt = (Get-Date).ToUniversalTime().ToString('o')
} | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $stateFile -Encoding UTF8

Write-Output "LAN Web ready: $url"
Write-Output 'Open that URL on a phone connected to the same LAN, then initialize or sign in with the Web management password.'
