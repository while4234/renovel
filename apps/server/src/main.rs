use std::{
    env, fs, io,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
};

use renovel_storage::Storage;
use runtime_contracts::HostKind;
use runtime_core::RuntimeService;

mod web_credentials;

const APP_IDENTIFIER: &str = "com.while4234.renovel";
const LEGACY_TEMP_DIR_NAME: &str = "renovel-web";
const WINDOWS_DATA_DIR_NAME: &str = ".renovel-data";

/// Resolve the standalone web host's data directory without tying it to the
/// current directory or the operating system's cleanup-managed temp folder.
/// On Windows, the native and standalone hosts share a stable per-user
/// directory outside the AppData virtualization scope, so switching between
/// packaged desktop and web launches does not create a second empty catalog.
fn default_data_dir() -> PathBuf {
    #[cfg(windows)]
    if let Some(root) = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME")) {
        return PathBuf::from(root).join(WINDOWS_DATA_DIR_NAME);
    }

    #[cfg(target_os = "macos")]
    if let Some(root) = env::var_os("HOME") {
        return PathBuf::from(root)
            .join("Library")
            .join("Application Support")
            .join(APP_IDENTIFIER);
    }

    if let Some(root) = env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(root).join(APP_IDENTIFIER);
    }
    if let Some(root) = env::var_os("HOME") {
        return PathBuf::from(root)
            .join(".local")
            .join("share")
            .join(APP_IDENTIFIER);
    }
    env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".renovel-data")
}

fn absolute_path(path: PathBuf) -> io::Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path);
    }
    Ok(env::current_dir()?.join(path))
}

/// Preserve data created by older standalone server builds.  The legacy
/// directory is copied, never removed, and only when the new persistent
/// directory has no database yet.  This makes the migration safe to retry and
/// avoids overwriting an existing native/desktop catalog.
fn migrate_legacy_data_dir(target: &Path, legacy: &Path) -> io::Result<bool> {
    let legacy_db = legacy.join("renovel.db");
    let target_db = target.join("renovel.db");
    if target_db.exists() || !legacy_db.is_file() {
        return Ok(false);
    }
    fs::create_dir_all(target)?;
    for name in [
        "renovel.db",
        "renovel.db-wal",
        "renovel.db-shm",
        "web-auth.json",
    ] {
        let source = legacy.join(name);
        let destination = target.join(name);
        if source.is_file() && !destination.exists() {
            fs::copy(source, destination)?;
        }
    }
    let source_blobs = legacy.join("blobs");
    let destination_blobs = target.join("blobs");
    if source_blobs.is_dir() {
        copy_directory_if_missing(&source_blobs, &destination_blobs)?;
    }
    Ok(true)
}

fn copy_directory_if_missing(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        if source_path.is_dir() {
            copy_directory_if_missing(&source_path, &destination_path)?;
        } else if source_path.is_file() && !destination_path.exists() {
            fs::copy(source_path, destination_path)?;
        }
    }
    Ok(())
}

fn resolve_data_dir() -> io::Result<PathBuf> {
    if let Some(configured) = env::var_os("RENOVEL_DATA_DIR") {
        return absolute_path(PathBuf::from(configured));
    }
    let target = default_data_dir();
    for legacy in legacy_data_dirs() {
        if migrate_legacy_data_dir(&target, &legacy)? {
            break;
        }
    }
    absolute_path(target)
}

fn legacy_data_dirs() -> Vec<PathBuf> {
    let mut directories = Vec::new();
    #[cfg(windows)]
    if let Some(root) = env::var_os("APPDATA") {
        directories.push(PathBuf::from(root).join(APP_IDENTIFIER));
    }
    directories.push(env::temp_dir().join(LEGACY_TEMP_DIR_NAME));
    directories
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bind = env::var("RENOVEL_BIND")
        .unwrap_or_else(|_| "127.0.0.1:4317".to_owned())
        .parse::<SocketAddr>()?;

    let data_dir = resolve_data_dir()?;
    let storage = Arc::new(Storage::open(
        data_dir.join("renovel.db"),
        data_dir.join("blobs"),
    )?);
    let allowed_origin =
        env::var("RENOVEL_ALLOWED_ORIGIN").unwrap_or_else(|_| format!("http://{bind}"));
    let setup_token = env::var("RENOVEL_SETUP_TOKEN").ok();
    let auth =
        renovel_server::file_auth(data_dir.join("web-auth.json"), allowed_origin, setup_token)?;
    let secrets = web_credentials::open(&storage, &data_dir)?;
    eprintln!("renovel secure web host listening on http://{bind}");
    renovel_server::serve_secure_with_secrets(
        bind,
        RuntimeService::with_storage(HostKind::Web, storage),
        auth,
        secrets,
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn legacy_data_is_copied_once_without_overwriting_persistent_data() {
        let legacy = TempDir::new().expect("legacy");
        let target = TempDir::new().expect("target");
        fs::create_dir_all(legacy.path().join("blobs")).expect("legacy blobs");
        fs::write(legacy.path().join("renovel.db"), b"legacy").expect("legacy db");
        fs::write(legacy.path().join("blobs/item"), b"blob").expect("legacy blob");
        assert!(migrate_legacy_data_dir(target.path(), legacy.path()).expect("migration"));
        assert_eq!(
            fs::read(target.path().join("renovel.db")).expect("db"),
            b"legacy"
        );
        assert_eq!(
            fs::read(target.path().join("blobs/item")).expect("blob"),
            b"blob"
        );

        fs::write(target.path().join("renovel.db"), b"new").expect("new db");
        assert!(!migrate_legacy_data_dir(target.path(), legacy.path()).expect("repeat"));
        assert_eq!(
            fs::read(target.path().join("renovel.db")).expect("db"),
            b"new"
        );
    }

    #[test]
    fn default_data_dir_is_not_the_cleanup_managed_temp_directory() {
        assert!(!default_data_dir().starts_with(env::temp_dir()));
    }

    #[cfg(windows)]
    #[test]
    fn windows_default_data_dir_is_outside_appdata_virtualization_scope() {
        let path = default_data_dir();
        let app_data = env::var_os("APPDATA").map(PathBuf::from);
        assert!(path.ends_with(WINDOWS_DATA_DIR_NAME));
        assert_ne!(path, app_data.unwrap_or_default().join(APP_IDENTIFIER));
    }
}
