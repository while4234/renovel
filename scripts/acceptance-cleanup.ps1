param(
    [switch]$Apply,
    [ValidateRange(3, 20)][int]$Keep = 3,
    [switch]$PruneBuildOutputs,
    [switch]$PruneAcceptanceDatabases,
    [switch]$PruneLegacyBackups
)

$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$evidenceRoot = [IO.Path]::GetFullPath((Join-Path $projectRoot '.codex/acceptance-image'))
$targetRoot = [IO.Path]::GetFullPath((Join-Path $projectRoot 'target'))
$codexRoot = [IO.Path]::GetFullPath((Join-Path $projectRoot '.codex'))
if (!(Test-Path -LiteralPath $evidenceRoot -PathType Container)) { return }

$evidencePrefix = $evidenceRoot + [IO.Path]::DirectorySeparatorChar
$targetPrefix = $targetRoot + [IO.Path]::DirectorySeparatorChar
$codexPrefix = $codexRoot + [IO.Path]::DirectorySeparatorChar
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
$retainedNames = @($retained | Where-Object { $_ } | ForEach-Object { $_.Name })
$obsoleteNames = @($obsolete | Where-Object { $_ } | ForEach-Object { $_.Name })
$packageFiles = @($obsolete | Where-Object { $_ } | ForEach-Object { $_.Files })

$buildDirectories = @()
$buildFiles = @()
$databaseFiles = @()
$legacyBackupDirectories = @()
if ($PruneBuildOutputs) {
    if (Test-Path -LiteralPath $targetRoot -PathType Container) {
        $buildDirectories += Get-ChildItem -LiteralPath $targetRoot -Directory -Force | Where-Object {
            $_.Name -notin @('release', 'sherpa-onnx-prebuilt')
        }
    }
    $buildDirectories += Get-ChildItem -LiteralPath $evidenceRoot -Directory -Recurse -Force | Where-Object {
        $_.Name -eq 'target' -or $_.Name -match '-target$'
    }

    $outerBuildDirectories = [Collections.Generic.List[IO.DirectoryInfo]]::new()
    foreach ($directory in ($buildDirectories | Sort-Object { $_.FullName.Length })) {
        $nested = $false
        foreach ($selected in $outerBuildDirectories) {
            if ($directory.FullName.StartsWith($selected.FullName + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
                $nested = $true
                break
            }
        }
        if (!$nested) { $outerBuildDirectories.Add($directory) }
    }
    $buildDirectories = @($outerBuildDirectories.ToArray())

    $buildDirectoryPrefixes = @($buildDirectories | ForEach-Object { $_.FullName + [IO.Path]::DirectorySeparatorChar })
    $buildExtensions = @('.exe', '.dll', '.pdb', '.rlib', '.rmeta', '.o', '.obj', '.a', '.lib', '.exp', '.ilk', '.apk')
    $buildFiles = @(Get-ChildItem -LiteralPath $evidenceRoot -File -Recurse -Force | Where-Object {
        $relative = $_.FullName.Substring($evidenceRoot.Length + 1).Replace('\', '/')
        $isDistribution = $relative -match '(^|/)(packages|releases)/'
        $insideBuildDirectory = $false
        foreach ($buildPrefix in $buildDirectoryPrefixes) {
            if ($_.FullName.StartsWith($buildPrefix, [StringComparison]::OrdinalIgnoreCase)) { $insideBuildDirectory = $true; break }
        }
        !$isDistribution -and !$insideBuildDirectory -and $buildExtensions -contains $_.Extension.ToLowerInvariant()
    })
}
if ($PruneAcceptanceDatabases) {
    $databaseFiles = @(Get-ChildItem -LiteralPath $evidenceRoot -File -Recurse -Force | Where-Object {
        $_.Name -match '\.db(?:-(?:wal|shm))?$' -and
        $_.FullName.Substring($evidenceRoot.Length + 1).Split([IO.Path]::DirectorySeparatorChar)[0] -match '^20\d{6}'
    })
}
if ($PruneLegacyBackups) {
    $legacyBackupPaths = @(
        '.codex/acceptance-original-backup',
        '.codex/android-live-data-final-correction-backup',
        '.codex/desktop-db-backup-20261007-115706',
        '.codex/desktop-native-data-backup-20261007-121020',
        '.codex/desktop-native-data-backup-20261007-121135',
        '.codex/live-data-final-correction-backup',
        '.codex/desktop-schema23-backup',
        '.codex/android-db-snapshot',
        '.codex/android-db-clean',
        '.codex/tmp/db-backup-20261003-124156',
        '.codex/tmp/dbcopy',
        '.codex/acceptance-image/20261026-character-batch/android-backup'
    )
    $legacyBackupDirectories = @($legacyBackupPaths | ForEach-Object {
        $path = Join-Path $projectRoot $_
        if (Test-Path -LiteralPath $path -PathType Container) { Get-Item -LiteralPath $path -Force }
    })
}

$removeFiles = @($packageFiles + $buildFiles + $databaseFiles | Sort-Object FullName -Unique)
$buildDirectoryFiles = @($buildDirectories | ForEach-Object { Get-ChildItem -LiteralPath $_.FullName -File -Recurse -Force })
$legacyBackupFiles = @($legacyBackupDirectories | ForEach-Object { Get-ChildItem -LiteralPath $_.FullName -File -Recurse -Force })
$allCandidateFiles = @($removeFiles + $buildDirectoryFiles + $legacyBackupFiles | Sort-Object FullName -Unique)
$candidateBytes = [long](($allCandidateFiles | Measure-Object Length -Sum).Sum)

$running = @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath })
foreach ($file in $removeFiles + $buildDirectoryFiles + $legacyBackupFiles) {
    $resolved = (Resolve-Path -LiteralPath $file.FullName).ProviderPath
    if ((!$resolved.StartsWith($evidencePrefix, [StringComparison]::OrdinalIgnoreCase) -and
         !$resolved.StartsWith($codexPrefix, [StringComparison]::OrdinalIgnoreCase)) -or
        ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "Unsafe cleanup target: $resolved" }
    for ($parent = $file.Directory; $parent -and ($parent.FullName.StartsWith($evidenceRoot, [StringComparison]::OrdinalIgnoreCase) -or $parent.FullName.StartsWith($codexRoot, [StringComparison]::OrdinalIgnoreCase)); $parent = $parent.Parent) {
        if ($parent.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Refusing linked cleanup parent: $($parent.FullName)" }
    }
    if ($running | Where-Object { $resolved.StartsWith(([IO.Path]::GetDirectoryName($_.ExecutablePath) + [IO.Path]::DirectorySeparatorChar), [StringComparison]::OrdinalIgnoreCase) }) {
        throw "A process is using cleanup target: $resolved"
    }
}

foreach ($directory in $buildDirectories + $legacyBackupDirectories) {
    $resolved = (Resolve-Path -LiteralPath $directory.FullName).ProviderPath
    $allowed = $resolved.StartsWith($evidencePrefix, [StringComparison]::OrdinalIgnoreCase) -or
        $resolved.StartsWith($targetPrefix, [StringComparison]::OrdinalIgnoreCase) -or
        $resolved.StartsWith($codexPrefix, [StringComparison]::OrdinalIgnoreCase)
    if (!$allowed -or ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "Unsafe cleanup directory: $resolved" }
    $nestedReparsePoints = @(Get-ChildItem -LiteralPath $resolved -Recurse -Force -ErrorAction Stop | Where-Object {
        $_.Attributes -band [IO.FileAttributes]::ReparsePoint
    })
    if ($nestedReparsePoints.Count) { throw "Refusing cleanup directory with linked contents: $resolved" }
    if ($running | Where-Object { $_.ExecutablePath.StartsWith(($resolved + [IO.Path]::DirectorySeparatorChar), [StringComparison]::OrdinalIgnoreCase) }) {
        throw "A process is using cleanup directory: $resolved"
    }
}

$before = (Get-PSDrive -Name ([IO.Path]::GetPathRoot($projectRoot).Substring(0, 1))).Free
$report = [ordered]@{
    applied = [bool]$Apply
    retainedBatches = $retainedNames
    removedBatches = $obsoleteNames
    packageFiles = $packageFiles.Count
    buildFiles = $buildFiles.Count
    acceptanceDatabaseFiles = $databaseFiles.Count
    buildDirectories = @($buildDirectories | ForEach-Object { $_.FullName.Substring($projectRoot.Length + 1) })
    legacyBackupDirectories = @($legacyBackupDirectories | ForEach-Object { $_.FullName.Substring($projectRoot.Length + 1) })
    candidateFiles = $allCandidateFiles.Count
    candidateBytes = $candidateBytes
    freeBytesBefore = $before
    packageFileList = @($packageFiles | ForEach-Object { $_.FullName.Substring($evidenceRoot.Length + 1) })
    buildFileList = @($buildFiles | ForEach-Object { $_.FullName.Substring($evidenceRoot.Length + 1) })
    acceptanceDatabaseFileList = @($databaseFiles | ForEach-Object { $_.FullName.Substring($evidenceRoot.Length + 1) })
}
if ($Apply) {
    foreach ($file in $removeFiles) { Remove-Item -LiteralPath $file.FullName -Force }
    foreach ($directory in $buildDirectories + $legacyBackupDirectories) { Remove-Item -LiteralPath $directory.FullName -Recurse -Force }
    $report.freeBytesAfter = (Get-PSDrive -Name ([IO.Path]::GetPathRoot($projectRoot).Substring(0, 1))).Free
    $report | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $evidenceRoot 'cleanup-latest.json') -Encoding UTF8
}
$report | ConvertTo-Json -Depth 5
