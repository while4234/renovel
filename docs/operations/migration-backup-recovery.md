# Migration, backup, and recovery

## Data layout

The Web data directory (`RENOVEL_DATA_DIR`) contains:

- `renovel.db` — SQLite state and append-only revisions;
- `blobs/` — content-addressed source, split, summary, rewrite, and export
  blobs; and
- `web-auth.json` — the Argon2id password hash and session metadata, never the
  management password itself.

Keep these entries together. A database without its blob directory is not a
recoverable project; a blob directory without its database has no references.

## Windows desktop persistence

The packaged native desktop build uses `%USERPROFILE%\\.renovel-data` on
Windows. The standalone Web host uses the same directory by default, and
`RENOVEL_DATA_DIR` still overrides it when an operator intentionally selects a
different location. This directory is outside the AppData package/Explorer
virtualization boundary, so launching `renovel-native.exe` from Explorer,
starting it from a shell, and rebuilding the executable all reuse the same
SQLite database and blob store.

On first launch after this change, the native host copies missing files from
the former Tauri AppData directory into `%USERPROFILE%\\.renovel-data` without
deleting or overwriting either side. The standalone host also recognizes the
old AppData directory and the legacy temporary Web directory. After the
migration, new imports and template revisions are written directly to the
stable directory; later launches only reopen that directory and do not repeat a
destructive copy. Keep the database, WAL/SHM files, `web-auth.json`, and
`blobs/` together when backing it up.

## Planned backup on Windows

Stop new work and stop the Web process gracefully before copying a backup. A
graceful stop lets SQLite finish its WAL writes and lets workers persist their
latest durable snapshot.

```powershell
$data = "D:\data\renovel"
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$backup = "D:\backups\renovel-$stamp"
New-Item -ItemType Directory -Force $backup | Out-Null
Copy-Item "$data\renovel.db" "$backup\renovel.db"
Copy-Item "$data\web-auth.json" "$backup\web-auth.json"
Copy-Item "$data\blobs" "$backup\blobs" -Recurse
Get-FileHash "$backup\renovel.db" -Algorithm SHA256
Get-ChildItem "$backup\blobs" -File | Get-FileHash -Algorithm SHA256
```

Record the timestamp and hashes with the backup. Do not put the backup below
the repository or commit it. A live copy made while the process is writing is
not an accepted backup procedure; use a maintenance window or an authorized
SQLite-aware backup service.

## Restore into an isolated directory

1. Stop the service and keep the failed data directory untouched for forensic
   comparison.
2. Copy `renovel.db`, `blobs/`, and `web-auth.json` from the selected backup
   into a new data directory.
3. Verify the database and blob hashes, then start the candidate binary with
   `RENOVEL_DATA_DIR` pointing at that new directory.
4. Check `/api/health`, authenticate, reopen the affected project, and inspect
   source/rewrite/export hashes before accepting new work.

The storage migration chain is additive through schema version **12**. Opening
an older database applies only known migrations. Opening a database whose
`schema_migrations` value is newer than the binary's supported version stops
with `UnsupportedSchemaVersion`; it does not perform an unsafe downgrade. Keep
the prior binary beside every backup when a rollback may be needed.

The Rust storage tests and the PR-23/PR-24 neutral acceptance tests verify
`backup_to`, `restore_from`, schema 12, referenced blobs, and result counts.
They use temporary directories and contain no user data.

## Rollback

Stop new runs, preserve the current data directory, restore the previous
binary, and point it at a verified compatible copy of the database and blobs.
Do not delete a database to force a migration. If the target binary reports a
newer schema, restore the matching newer binary or obtain an explicit migration
plan; never edit `schema_migrations` by hand.

Android stores the same logical database and blobs in app-private storage. This
acceptance pass did not run an Android UI backup/restore or claim an OS backup
contract. Preserve the app through the device's authorized backup mechanism
only after confirming that mechanism and its restore permissions on the target
device.
