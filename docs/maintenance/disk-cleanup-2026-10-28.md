# 2026-10-28 reNovel backup space maintenance

The user requested cleanup of this project's D-drive backups to free disk space.

## Result

- Reviewed 71 obsolete isolated backup/data-copy targets containing 23,799 files, totaling 17.816 GiB logically. The native PowerShell deletion request was rejected before process creation with only `blocked by policy`; no detailed reason was provided. No files were deleted, and deletion was not retried through another tool or wrapper.
- Used content-preserving NTFS compression (`compact.exe /C /A /Q`) on 48 older offline SQLite database/WAL files instead. All 48 commands succeeded. Their logical size was 14.931 GiB.
- D free space increased from 39,106,985,984 to 44,295,712,768 bytes during compression: 5,188,726,784 bytes (about 4.83 GiB). Other development sessions were active; the earlier increase from the initial disk audit is not attributed to this task.
- Windows allocated-size measurements independently confirm a reduction from 16,031,888,944 to 10,842,877,952 bytes: **5,189,010,992 bytes (4.833 GiB) reclaimed**. This file-specific measurement is the reported saving. At final verification D free space was 31.902 GiB; concurrent writes continued after compression.
- The two protected schema26/schema27 recovery copies, current acceptance evidence/packages, original application data, models, toolchains, active build trees, Git history and source working backups were retained.

## Validation and records

- The two retained recovery databases passed read-only SQLite `quick_check` before maintenance; their 1,415 files were hashed for preservation checks.
- All 48 compressed files retained their exact SHA-256 hashes. All 1,415 files in the two protected recovery copies retained their hashes, and all 23,799 files in the reviewed deletion scope still exist. Final results are in `.codex/disk-cleanup-20261028/verification.json`.
- Additional read-only, immutable SQLite checks passed for 36 of 39 compressed database files. Three old 2026-10-07 snapshots did not pass the standalone check, which ignores accompanying WAL files; their contents are byte-identical to before compression. This task does not claim those three standalone database files are valid recovery points. The two protected recovery databases passed their separate checks.
- Local metadata inventory, reviewed scope, before hashes, compression receipts and disk measurements remain under the ignored `.codex/disk-cleanup-20261028/` directory. It contains no copied database contents.
- Product code was not modified by this maintenance. Native builds, installed UI acceptance and `check:ci` are not applicable to a file-preserving backup compression operation; none are claimed as run.
- Concurrent development changes and their staged files belong to the ongoing listening/updater work. This maintenance does not commit or publish those changes.
- Maintenance documentation is committed locally; no remote push is performed for this filesystem operation. The shared handoff retains the other window's existing updater state and staged changes.

NTFS compression is transparent to normal file reads and does not require extracting an archive. Actual backup deletion remains blocked by automatic approval.
