param([switch]$Apply, [ValidateRange(3, 20)][int]$Keep = 3)
$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$evidenceRoot = [IO.Path]::GetFullPath((Join-Path $projectRoot '.codex/acceptance-image'))
if (!(Test-Path -LiteralPath $evidenceRoot -PathType Container)) { return }
$prefix = $evidenceRoot + [IO.Path]::DirectorySeparatorChar
$batches = @(Get-ChildItem -LiteralPath $evidenceRoot -Directory | Where-Object Name -Match '^20\d{6}' | ForEach-Object {
    $batch = $_
    if ($batch.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Refusing linked batch: $($batch.Name)" }
    $files = @(Get-ChildItem -LiteralPath $batch.FullName -File -Recurse | Where-Object {
        $relative = $_.FullName.Substring($batch.FullName.Length + 1).Replace('\', '/')
        ($relative -match '^(packages[^/]*/|releases/|installed[^/]*/)' -or $relative -notmatch '/' -or $_.Extension.ToLowerInvariant() -in @('.apk', '.msi')) -and
        $_.Extension.ToLowerInvariant() -in @('.exe', '.msi', '.apk', '.zip', '.7z', '.sig', '.dll', '.pdb')
    })
    if ($files.Count) {
        [PSCustomObject]@{ Name = $batch.Name; Files = $files; LastPackageUtc = ($files | Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1).LastWriteTimeUtc }
    }
} | Sort-Object LastPackageUtc -Descending)
$retained = @($batches | Select-Object -First $Keep)
$obsolete = @($batches | Select-Object -Skip $Keep)
$candidates = @($obsolete | ForEach-Object { $_.Files })
$running = @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) })
foreach ($file in $candidates) {
    $resolved = (Resolve-Path -LiteralPath $file.FullName).ProviderPath
    if (!$resolved.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "Unsafe cleanup target: $resolved" }
    for ($parent = $file.Directory; $parent -and $parent.FullName.StartsWith($evidenceRoot, [StringComparison]::OrdinalIgnoreCase); $parent = $parent.Parent) {
        if ($parent.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Refusing linked cleanup parent: $($parent.FullName)" }
    }
    # Refuse any candidate inside an installation currently used by a process.
    if ($running | Where-Object { $resolved.StartsWith(([IO.Path]::GetDirectoryName($_.ExecutablePath) + '\'), [StringComparison]::OrdinalIgnoreCase) }) { throw "An old acceptance installation is still running: $resolved" }
}
$bytes = ($candidates | Measure-Object Length -Sum).Sum
$before = (Get-PSDrive -Name ([IO.Path]::GetPathRoot($projectRoot).Substring(0, 1))).Free
$report = [ordered]@{ applied = [bool]$Apply; retainedBatches = @($retained.Name); removedBatches = @($obsolete.Name); candidateFiles = $candidates.Count; candidateBytes = $bytes; freeBytesBefore = $before; files = @($candidates | ForEach-Object { $_.FullName.Substring($prefix.Length) }) }
if ($Apply) {
    foreach ($file in $candidates) { Remove-Item -LiteralPath $file.FullName -Force }
    $report.freeBytesAfter = (Get-PSDrive -Name ([IO.Path]::GetPathRoot($projectRoot).Substring(0, 1))).Free
    $report | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $evidenceRoot 'cleanup-latest.json') -Encoding UTF8
}
$report | ConvertTo-Json -Depth 5
