param([switch]$ReadToken)
$ErrorActionPreference = 'Stop'
$credentialDirectory = Join-Path $env:LOCALAPPDATA 'RENovel-release'
$credentialFile = Join-Path $credentialDirectory 'gitee-token.dpapi'

if ($ReadToken) {
    if (-not (Test-Path -LiteralPath $credentialFile)) { throw 'Run release:auth:gitee first.' }
    $secret = (Get-Content -LiteralPath $credentialFile -Raw).Trim() | ConvertTo-SecureString
} else {
    Write-Host 'RENovel Gitee release authorization'
    Write-Host 'Use a repository-scoped token for RondleLiu/renovel-releases, projects only.'
    Write-Host 'Paste it below. It will be hidden and encrypted for this Windows user.'
    Write-Host 'Do not paste your password, or send the token to chat.'
    $secret = Read-Host 'Gitee token' -AsSecureString
}

$pointer = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secret)
try {
    $token = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($pointer)
    if ($ReadToken) {
        [Console]::Out.Write($token)
    } else {
        try {
            $releaseRepo = Invoke-RestMethod -Uri 'https://gitee.com/api/v5/repos/RondleLiu/renovel-releases' -Headers @{ Authorization = "Bearer $token" } -TimeoutSec 30
        } catch {
            Write-Host ('Gitee authorization failed (HTTP ' + [int]$_.Exception.Response.StatusCode + '). No credential was saved.')
            Read-Host 'Press Enter to close' | Out-Null
            exit 1
        }
        if ([string]::IsNullOrWhiteSpace($token) -or $releaseRepo.full_name -cne 'RondleLiu/renovel-releases') { throw 'Invalid release repository authorization.' }
        New-Item -ItemType Directory -Path $credentialDirectory -Force | Out-Null
        $secret | ConvertFrom-SecureString | Set-Content -LiteralPath $credentialFile -Encoding ASCII
        Write-Host 'Authorization saved for RENovel release publishing.'
        Write-Host 'You may close this window and reply: authorization saved.'
        Read-Host 'Press Enter to close' | Out-Null
    }
} finally {
    $token = $null
    [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($pointer)
    $secret.Dispose()
}
