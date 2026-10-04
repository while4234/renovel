# Android host

The Android build uses the same Rust runtime and storage service as the desktop host. App data stays under the Tauri app-data directory (`renovel.db` and `blobs`), keyed by the stable package identifier `com.while4234.renovel`; normal APK updates therefore reopen the same catalog. Android uninstall/clear-data still removes app-private data by platform design, so user backups remain necessary before those operations. The Android host does not expose that directory to the user or turn a document-provider URI into a filesystem path.

## Local setup

Install the Android SDK command-line tools, platform-tools, an Android platform and build-tools version supported by the Tauri release. Set `ANDROID_HOME` (or `ANDROID_SDK_ROOT`) to the SDK directory, then install the Rust Android target needed by the device ABI. From the repository root:

```powershell
npm.cmd install
npx.cmd tauri android init
npx.cmd tauri android dev
npx.cmd tauri android build
```

The generated `apps/native/src-tauri/gen/` project is build output and is intentionally not committed. The tracked `tauri-plugin-android-bridge` library is copied into that project by its Tauri plugin build script.

## Document and export boundaries

Import uses Android `ACTION_OPEN_DOCUMENT` with a plain-text MIME filter and a persistable read grant. Export uses `ACTION_CREATE_DOCUMENT` for each artifact. The bridge accepts only `content://` URIs, reads and writes through `ContentResolver`, applies a 50 MiB per-document bound, and returns owned bytes or a SHA-256 write result to the Rust/UI boundary. No broad storage permission is requested and no URI is passed to `std::fs`.

## Credentials and lifecycle

Provider secrets are encrypted with an AES-GCM key kept in the Android Keystore. The encrypted values are stored in private app preferences; they are never placed in runtime status or logs. `onPause`/`onStop` and `onResume` emit lifecycle events. Android memory callbacks emit `low_memory`; the Rust lifecycle state records background and low-memory status, while durable pipeline snapshots and restart recovery keep interrupted work resumable.

The UI displays a background/low-memory notice and sends the lifecycle state to the native host. Remote mode continues to advertise server-side persistence: closing or backgrounding the Android client does not stop a task that is running on the remote service.
