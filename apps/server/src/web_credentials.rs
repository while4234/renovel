//! The standalone Web server stores API keys in its host OS keyring, scoped
//! to the database directory. Browser DTOs and SQLite retain opaque references.

use std::{path::Path, sync::Arc};

use keyring::Entry;
use renovel_providers::{PlatformSecretStore, SecretStoreError, SecretValue};
use renovel_storage::Storage;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub fn open(storage: &Storage, data_dir: &Path) -> Result<Arc<PlatformSecretStore>, String> {
    let directory = data_dir
        .canonicalize()
        .map_err(|_| "Web data directory is unavailable")?;
    let digest = format!(
        "{:x}",
        Sha256::digest(directory.to_string_lossy().as_bytes())
    );
    let service = format!("renovel-web-{}", &digest[..24]);
    let writer_service = service.clone();
    let deleter_service = service.clone();
    let secrets = Arc::new(PlatformSecretStore::with_persistent_storage(
        move |reference, secret| {
            Entry::new(&writer_service, reference)
                .and_then(|entry| entry.set_password(secret))
                .map_err(|_| SecretStoreError::Unavailable)
        },
        move |reference| match Entry::new(&deleter_service, reference)
            .and_then(|entry| entry.delete_credential())
        {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(SecretStoreError::Unavailable),
        },
    ));
    for model in storage
        .list_model_records()
        .map_err(|_| "Cannot read Web model catalog")?
    {
        let Some(reference) = model.credential_ref else {
            continue;
        };
        let entry = Entry::new(&service, &reference)
            .map_err(|_| "Web OS credential store is unavailable")?;
        match entry.get_password() {
            Ok(secret) => {
                let secret = Zeroizing::new(secret);
                secrets
                    .put_sync_secret(&reference, SecretValue::new(secret.as_str()))
                    .map_err(|_| "Cannot restore Web model credential")?;
            }
            Err(keyring::Error::NoEntry) => {}
            Err(_) => return Err("Web OS credential store is unavailable".to_owned()),
        }
    }
    Ok(secrets)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use renovel_providers::SecretStore;

    #[tokio::test]
    #[ignore = "writes a temporary fixture to the current user's OS keyring"]
    async fn web_credentials_survive_restart_and_delete_from_os_storage() {
        let directory = tempfile::tempdir().unwrap();
        let storage = Storage::open(
            directory.path().join("fixture.db"),
            directory.path().join("blobs"),
        )
        .unwrap();
        let reference = format!("fixture-{}", uuid::Uuid::new_v4());
        storage
            .create_model_with_connection(
                "custom",
                "fixture-model",
                "Fixture",
                "{}",
                Some(&reference),
            )
            .unwrap();
        let initial = open(&storage, directory.path()).unwrap();
        initial
            .put(&reference, SecretValue::new("test-only-fixture-value"))
            .await
            .unwrap();
        drop(initial);
        let restarted = open(&storage, directory.path()).unwrap();
        let restored = restarted.get(&reference).await.unwrap();
        // Remove the exact fixture before assertions so a regression does not
        // leave a credential in the OS store.
        restarted.delete(&reference).await.unwrap();
        assert_eq!(restored.unwrap().as_str(), "test-only-fixture-value");
        drop(restarted);
        assert!(
            open(&storage, directory.path())
                .unwrap()
                .get(&reference)
                .await
                .unwrap()
                .is_none()
        );
    }
}
