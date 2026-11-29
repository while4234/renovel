[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$deploymentRoot = $PSScriptRoot
$hostScript = Join-Path $deploymentRoot 'web-host.ps1'
$tunnelScript = Join-Path $deploymentRoot 'named-tunnel.ps1'
$lanScript = Join-Path $deploymentRoot 'lan-gateway.ps1'
$log = Join-Path $deploymentRoot 'logs\standalone-health.log'
$origin = 'https://renovel.top'

function Write-Health([string]$message) {
    Add-Content -LiteralPath $log -Value ('{0:o} {1}' -f [DateTimeOffset]::Now, $message)
}

function Start-NamedTunnel {
    # This host's DNS uses synthetic answers. Use the previously verified edge
    # addresses and select the currently preferred source after network changes.
    $addresses = @(Get-NetIPAddress -InterfaceAlias WLAN -AddressFamily IPv6 -ErrorAction SilentlyContinue |
        Where-Object { $_.AddressState -eq 'Preferred' -and $_.IPAddress -match '^[23]' })
    $source = $addresses | Sort-Object { $_.SuffixOrigin -ne 'Link' } | Select-Object -First 1
    if (!$source) { throw 'No preferred global WLAN IPv6 address is available.' }
    $env:TUNNEL_EDGE = '[2606:4700:a8::6]:7844,[2606:4700:a0::7]:7844,[2606:4700:a8::7]:7844,[2606:4700:a0::4]:7844'
    $env:TUNNEL_EDGE_BIND_ADDRESS = $source.IPAddress
    & $tunnelScript -Action Start | Out-Null
}

New-Item -ItemType Directory -Force -Path (Split-Path $log) | Out-Null
$disconnected = 0
while ($true) {
    $hostReady = $false
    try {
        $status = (& $hostScript -Action Status) | ConvertFrom-Json -ErrorAction SilentlyContinue
        if (!$status.ApiRunning -or !$status.ProxyRunning) {
            if ($status.ApiRunning -or $status.ProxyRunning) { & $hostScript -Action Stop | Out-Null }
            & $hostScript -Action Start -PublicOrigin $origin | Out-Null
            Write-Health 'Local API and proxy started.'
        }
        $hostReady = $true
    } catch { Write-Health "Local host startup failed: $($_.Exception.Message)" }
    if ($hostReady) {
        try {
            if (!(& $lanScript -Action Status)) {
                & $lanScript -Action Start
                Write-Health 'Fixed LAN gateway started.'
            }
        } catch { Write-Health "LAN startup failed: $($_.Exception.Message)" }
        try {
            $tunnel = (& $tunnelScript -Action Status) | ConvertFrom-Json
            if ($tunnel.Connected) { $disconnected = 0 }
            elseif (!$tunnel.Running -or ++$disconnected -ge 3) {
                if ($tunnel.Running) { & $tunnelScript -Action Stop | Out-Null }
                Start-NamedTunnel
                $disconnected = 0
                Write-Health 'Public tunnel connected.'
            }
        } catch { Write-Health "Public tunnel startup failed: $($_.Exception.Message)" }
    }
    Start-Sleep -Seconds 15
}
