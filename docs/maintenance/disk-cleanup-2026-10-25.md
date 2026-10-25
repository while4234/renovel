# 2026-10-25 disk cleanup

The user requested a C/D disk audit, deletion of clearly disposable files, and literal PowerShell commands for items requiring their judgment.

## Completed

- Deleted 87 reviewed targets: 15 reNovel build/crash artifacts (35.11 GiB logical), 33 ainovel Go build caches (8.23 GiB), 27 C-drive caches/install remnants (4.11 GiB), and 12 old quarantined caches/installers/dumps (5.75 GiB).
- C free space increased from 8.80 to 12.93 GiB; D increased from 21.54 to 66.82 GiB. The measured increase was about 49.42 GiB; background writes may cause small variations.
- All targets were checked for exact resolved paths and reparse points. Project targets contained no Git-tracked files. A pnpm cache containing a reparse point was excluded. WeGame cleanup was restricted to HTTP/code-cache leaves, preserving browser profile state.
- All 87 deleted targets were verified absent. All 388 previously tracked reNovel files and the current Windows installer/Android APK retained identical SHA-256 hashes before maintenance documentation updates.
- Product source, current release packages, databases, manuscripts, media originals, tools, active emulator, current Docker storage and Git history were preserved. No product build/test was needed for this filesystem-only maintenance.

## Additional deletion blocked

Two supplemental native PowerShell deletion requests were rejected before process creation with only `blocked by policy`; no detailed reason was supplied. The same targets were not retried through another tool or wrapper. These five targets remain:

- `C:\temp\renovel-sync-repro\target`: 3.12 GiB generated Cargo output; preserve sibling source/manifests.
- Two `OptGuideOnDeviceModel` directories inside the old `D:\workspace\tavo\RolePlayCard-Progressive-V18` test profiles: 7.95 GiB total.
- Two generated-media directories in `D:\Cleanup-Quarantine-20260812`: 7.25 GiB total. All 2,193 files matched retained CowWechat originals by SHA-256; only the quarantine copies were proposed for deletion.

The five retained targets total 18.32 GiB. Additional user-review candidates include large game archives, old virtual-disk backups, personal media and recent acceptance backups. Modification timestamps do not establish last use. Some old projects have uncommitted changes and were preserved.

## Local audit artifacts

`D:\DiskCleanupReports\20261025` contains the Chinese report, individually selectable PowerShell commands, directory/file CSVs, original metadata scans, 87-target deletion receipts, duplicate verification, package/source hashes and disk-space measurements. Those machine-specific artifacts stay outside Git.

The initial scan read about 1.97 million files. Protected paths and reparse points were skipped; the directory sums are not a complete physical-disk accounting. No permissions or security settings were changed.

No push was requested. This maintenance record is committed locally under the standing Git stewardship rule.
