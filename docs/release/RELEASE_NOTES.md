# RENovel 0.1.0 release notes

## Included

- Windows Web server and Vite UI bundle with authenticated loopback operation,
  exact-origin/CSRF checks, durable runs, and provider-host restrictions.
- Windows desktop native executable using the shared runtime and persistent
  app-data boundary.
- Android arm64 debug APK retained from the verified direct Gradle build.
- Append-only source, summary, scene-review, rewrite, comparison, and export
  snapshots with SHA-256 and same-scope statistics.
- Local release evidence packaging via `npm.cmd run release:check`, including
  `manifest.json` and `SHA256SUMS.txt`.

## Upgrade and recovery

Stop the service, back up `renovel.db`, `blobs/`, and `web-auth.json`, then
start the new binary against the retained data directory. The migration chain
is additive through schema version 12. A binary that sees a newer schema stops
with `UnsupportedSchemaVersion`; it does not downgrade the database. See
[`docs/operations/migration-backup-recovery.md`](../operations/migration-backup-recovery.md).

## Known limits

- This checkout has local Windows Web/Desktop and direct Android artifact
  evidence. It has no public HTTPS/DNS deployment, signed installer, live
  provider request, Android SAF/Keystore UI, or real-device acceptance.
- The standard Tauri Android CLI package step is `BLOCKED_PLATFORM` on this
  Windows runner because its `jniLibs` symlink needs a missing Windows
  privilege; the direct Gradle APK remains the recorded artifact.
- macOS, Linux, and iOS are deferred for the first release and must not be
  described as supported or passed.
- The release bundle is unsigned, local, and intentionally not published.
