[CmdletBinding()]
param([ValidateSet('Start', 'Stop', 'Status')][string]$Action = 'Status')

$ErrorActionPreference = 'Stop'
$lan = Get-NetIPAddress -AddressFamily IPv4 -AddressState Preferred |
    Where-Object {
        $_.IPAddress -notmatch '^(127\.|169\.254\.|198\.18\.|172\.29\.)' -and
        $_.PrefixOrigin -in @('Dhcp', 'Manual') -and
        $_.InterfaceAlias -match 'WLAN|Wi-Fi|Ethernet'
    } |
    Sort-Object @{ Expression = { if ($_.InterfaceAlias -match 'WLAN|Wi-Fi') { 0 } else { 1 } } }, InterfaceIndex |
    Select-Object -First 1 -ExpandProperty IPAddress
if (!$lan) { throw 'No preferred WLAN IPv4 address was found.' }
$lanOrigin = "http://${lan}:8791"
$lanParts = $lan.Split('.')
if ($lanParts.Count -ne 4) { throw "Unsupported WLAN IPv4 address: $lan" }
$lanNetwork = "$($lanParts[0]).$($lanParts[1]).$($lanParts[2]).0/24"
$gateway = Join-Path $PSScriptRoot 'lan-gateway'
$stateFile = Join-Path $gateway 'verification.json'
$binary = Join-Path $PSScriptRoot 'tools\caddy\caddy.exe'
$process = $null
if (Test-Path -LiteralPath $stateFile) {
    $record = (Get-Content -LiteralPath $stateFile -Raw | ConvertFrom-Json).Proxy
    $candidate = Get-Process -Id $record.Id -ErrorAction SilentlyContinue
    if ($candidate -and $candidate.Path -eq $binary -and
        $candidate.StartTime.ToUniversalTime().Ticks.ToString() -eq $record.StartTicks) {
        $process = $candidate
    }
}
if ($Action -eq 'Status') { return [bool]$process }
if ($Action -eq 'Stop') {
    if ($process) {
        Stop-Process -InputObject $process
        if (!$process.WaitForExit(10000)) { throw 'The owned LAN gateway did not stop.' }
    }
    return
}
if ($process) { return }
$config = Join-Path $gateway 'Caddyfile'
$env:RENOVEL_ALLOWED_ORIGIN = 'https://renovel.top'
$env:RENOVEL_LAN_ADDRESS = $lan
$env:RENOVEL_LAN_ORIGIN = $lanOrigin
$env:RENOVEL_LAN_NETWORK = $lanNetwork
$env:RENOVEL_WEB_UI_DIR = (Join-Path $PSScriptRoot 'app\ui').Replace('\', '/')
& $binary validate --config $config --adapter caddyfile | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'LAN Caddy config validation failed.' }
$process = Start-Process -FilePath $binary -WorkingDirectory $gateway -WindowStyle Hidden -PassThru `
    -ArgumentList @('run', '--config', ('"' + $config + '"'), '--adapter', 'caddyfile') `
    -RedirectStandardOutput (Join-Path $gateway 'stdout.log') `
    -RedirectStandardError (Join-Path $gateway 'stderr.log')
try {
    foreach ($attempt in 1..25) {
        if ($process.HasExited) { throw 'LAN Caddy exited. Check its stderr log.' }
        $listener = Get-NetTCPConnection -LocalAddress $lan -LocalPort 8791 -State Listen -ErrorAction SilentlyContinue
        if ($listener.OwningProcess -eq $process.Id) {
            [pscustomobject]@{
                LanUrl = "$lanOrigin/"
                Proxy = @{
                    Id = $process.Id
                    Path = $process.Path
                    StartTicks = $process.StartTime.ToUniversalTime().Ticks.ToString()
                }
            } | ConvertTo-Json | Set-Content -LiteralPath $stateFile -Encoding UTF8
            return
        }
        Start-Sleep -Milliseconds 200
    }
    throw 'LAN Caddy did not listen on the fixed endpoint.'
} catch {
    if (!$process.HasExited) { Stop-Process -InputObject $process }
    throw
}
