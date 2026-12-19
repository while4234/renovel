[CmdletBinding()]
param([ValidateSet('Start', 'Stop', 'Restart', 'Verify')][string]$Action = 'Restart')

$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
$deployment = Join-Path $project '.codex\web-deployment'
$templates = Join-Path $PSScriptRoot 'web-deployment'
$task = 'RENovel-Web-Standalone'
$hostScript = Join-Path $deployment 'web-host.ps1'
$tunnelScript = Join-Path $deployment 'named-tunnel.ps1'
$lanScript = Join-Path $deployment 'lan-gateway.ps1'
$lanDirectory = Join-Path $deployment 'lan-gateway'
$lanAddress = Get-NetIPAddress -AddressFamily IPv4 -AddressState Preferred |
    Where-Object {
        $_.IPAddress -notmatch '^(127\.|169\.254\.|198\.18\.|172\.29\.)' -and
        $_.PrefixOrigin -in @('Dhcp', 'Manual') -and
        $_.InterfaceAlias -match 'WLAN|Wi-Fi|Ethernet'
    } |
    Sort-Object @{ Expression = { if ($_.InterfaceAlias -match 'WLAN|Wi-Fi') { 0 } else { 1 } } }, InterfaceIndex |
    Select-Object -First 1 -ExpandProperty IPAddress
if (!$lanAddress) { throw 'No preferred WLAN IPv4 address was found.' }
$lan = "http://${lanAddress}:8791"
$origins = @('http://127.0.0.1:8790', $lan, 'https://renovel.top')
$workbenchIndex = Join-Path $deployment 'app/ui/workbench/index.html'

function Get-WorkbenchScriptVersions {
    foreach ($name in 'bridge.js', 'illustrations.js') {
        $resource = "/workbench/$name"
        $sha = (Get-FileHash -LiteralPath (Join-Path $deployment "app/ui$resource")).Hash
        [pscustomobject]@{
            Resource = $resource
            Url = $resource + '?v=' + $sha.Substring(0, 16).ToLowerInvariant()
            Sha256 = $sha
        }
    }
}

function Update-WorkbenchScriptLinks {
    $index = [IO.File]::ReadAllText($workbenchIndex)
    foreach ($asset in Get-WorkbenchScriptVersions) {
        $pattern = '(?<=src=")' + [regex]::Escape($asset.Resource) + '(?:\?[^"]*)?(?=")'
        $index = [regex]::Replace($index, $pattern, $asset.Url)
    }
    [IO.File]::WriteAllText($workbenchIndex, $index, [Text.UTF8Encoding]::new($false))
}

function Stop-Deployment {
    if ((Get-ScheduledTask -TaskName $task).State -eq 'Running') { Stop-ScheduledTask -TaskName $task }
    & $lanScript -Action Stop
    & $tunnelScript -Action Stop
    & $hostScript -Action Stop
}

function Start-Deployment {
    if ((Get-ScheduledTask -TaskName $task).State -eq 'Running') {
        throw 'Stop the existing scheduled task before applying its deployment configuration.'
    }
    New-Item -ItemType Directory -Force -Path $lanDirectory | Out-Null
    Copy-Item -LiteralPath (Join-Path $templates 'Caddyfile') -Destination $deployment -Force
    Copy-Item -LiteralPath (Join-Path $templates 'Lan.Caddyfile') -Destination (Join-Path $lanDirectory 'Caddyfile') -Force
    Copy-Item -LiteralPath (Join-Path $templates 'standalone-host.ps1'),(Join-Path $templates 'lan-gateway.ps1') -Destination $deployment -Force
    Update-WorkbenchScriptLinks
    Start-ScheduledTask -TaskName $task
}

function Confirm-Deployment {
    Add-Type -AssemblyName System.Net.Http
    $handler = [Net.Http.HttpClientHandler]::new()
    $handler.UseProxy = $false
    $handler.AllowAutoRedirect = $false
    $http = [Net.Http.HttpClient]::new($handler)
    $http.Timeout = [TimeSpan]::FromSeconds(5)
    $results = [ordered]@{}
    $hash = [Security.Cryptography.SHA256]::Create()
    try {
        $scripts = @(Get-WorkbenchScriptVersions)
        $deadline = (Get-Date).AddSeconds(120)
        do {
            foreach ($origin in $origins) {
                if ($results[$origin] -eq 'ready') { continue }
                try {
                    $status = $http.GetAsync("$origin/api/auth/status").GetAwaiter().GetResult()
                    try {
                        if (!$status.IsSuccessStatusCode) { throw "Auth status HTTP $([int]$status.StatusCode)" }
                        $auth = $status.Content.ReadAsStringAsync().GetAwaiter().GetResult() | ConvertFrom-Json
                        if (!$auth.initialized -or $auth.authenticated) { throw 'Expected an initialized login form.' }
                    } finally { $status.Dispose() }
                    $index = $http.GetAsync("$origin/").GetAwaiter().GetResult()
                    try {
                        if (!$index.IsSuccessStatusCode -or $index.Content.Headers.ContentType.MediaType -ne 'text/html') {
                            throw "Unexpected Web page response HTTP $([int]$index.StatusCode)"
                        }
                    } finally { $index.Dispose() }
                    $models = $http.GetAsync("$origin/api/models").GetAwaiter().GetResult()
                    try {
                        if ([int]$models.StatusCode -ne 401) { throw "Expected protected models API, got HTTP $([int]$models.StatusCode)" }
                    } finally { $models.Dispose() }
                    $workbench = $http.GetStringAsync("$origin/workbench/index.html").GetAwaiter().GetResult()
                    foreach ($asset in $scripts) {
                        if (!$workbench.Contains(('src="' + $asset.Url + '"'))) {
                            throw "The workbench links to an old version of $($asset.Resource)."
                        }
                        $bytes = $http.GetByteArrayAsync($origin + $asset.Url).GetAwaiter().GetResult()
                        $actual = [BitConverter]::ToString($hash.ComputeHash($bytes)).Replace('-', '')
                        if ($actual -ne $asset.Sha256) { throw "Served $($asset.Resource) differs from the deployment." }
                    }
                    $results[$origin] = 'ready'
                } catch { $results[$origin] = $_.Exception.GetBaseException().Message }
            }
            $pending = @($origins | Where-Object { $results[$_] -ne 'ready' })
            if ($pending.Count -and (Get-Date) -lt $deadline) { Start-Sleep -Seconds 3 }
        } while ($pending.Count -and (Get-Date) -lt $deadline)
        foreach ($origin in $origins) { Write-Output "$origin $($results[$origin])" }
        if ($pending.Count) { throw "Unverified Web endpoints: $($pending -join ', ')" }
    } finally { $hash.Dispose(); $http.Dispose() }
}

if (!(Test-Path -LiteralPath $hostScript) -or !(Test-Path -LiteralPath $tunnelScript)) {
    throw 'This command requires the provisioned Windows standalone deployment.'
}
if ($Action -in @('Stop', 'Restart')) {
    if (!(Test-Path -LiteralPath $lanScript)) {
        Copy-Item -LiteralPath (Join-Path $templates 'lan-gateway.ps1') -Destination $lanScript
    }
    Stop-Deployment
}
if ($Action -in @('Start', 'Restart')) { Start-Deployment }
if ($Action -ne 'Stop') { Confirm-Deployment }
