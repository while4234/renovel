[CmdletBinding()]
param([ValidateSet('Start', 'Stop', 'Status')][string]$Action = 'Status')

$ErrorActionPreference = 'Stop'
$lan = '192.168.1.8'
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
if (!(Get-NetIPAddress -InterfaceAlias WLAN -IPAddress $lan -AddressFamily IPv4 -ErrorAction SilentlyContinue |
        Where-Object { $_.AddressState -eq 'Preferred' })) {
    throw "The WLAN interface must retain $lan. Check its DHCP reservation."
}
$config = Join-Path $gateway 'Caddyfile'
$env:RENOVEL_ALLOWED_ORIGIN = 'https://renovel.top'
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
                LanUrl = "http://${lan}:8791/"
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
