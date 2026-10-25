use super::*;
use renovel_capabilities::images::normalize_image_model_config;
use std::borrow::Cow;

pub(super) fn model_config_with_image_capability<'a>(
    provider: &str,
    model_id: &str,
    raw: &'a str,
) -> Result<Cow<'a, str>, StorageError> {
    normalize_image_model_config(provider, model_id, raw)
        .map(|updated| updated.map_or(Cow::Borrowed(raw), Cow::Owned))
        .map_err(|error| StorageError::Io(io::Error::new(io::ErrorKind::InvalidData, error)))
}

/// Data-only, idempotent upgrade. Existing config_json is already part of
/// backup/sync; no new schema or duplicate catalog table is necessary.
pub(super) fn refresh_image_model_capabilities(
    connection: &Connection,
) -> Result<(), StorageError> {
    let transaction = connection.unchecked_transaction()?;
    let records = transaction
        .prepare("SELECT id, provider, model_id, config_json FROM models WHERE deleted_at IS NULL")?
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (id, provider, model_id, raw) in records {
        let updated = model_config_with_image_capability(&provider, &model_id, &raw)?;
        if updated.as_ref() == raw {
            continue;
        }
        transaction.execute(
            "UPDATE models SET config_json = ?1, config_hash = ?2, revision = revision + 1 WHERE id = ?3",
            params![updated.as_ref(), digest(updated.as_bytes()), id],
        )?;
    }
    transaction.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn previous_official_profiles_gain_durable_resolution_tiers_once() {
        let directory = tempfile::tempdir().unwrap();
        let db = directory.path().join("model.db");
        let blobs = directory.path().join("blobs");
        let id;
        {
            let storage = Storage::open(&db, &blobs).unwrap();
            let mut old =
                renovel_capabilities::images::official_image_capability("nano-banana-2-1").unwrap();
            old.profile.as_mut().unwrap().revision = 2;
            old.resolution = None;
            let raw = json!({"imageCapability":old}).to_string();
            id = storage
                .create_model("custom_image", "nano-banana-2-1", "Nano", "{}")
                .unwrap()
                .id;
            storage
                .lock()
                .unwrap()
                .execute(
                    "UPDATE models SET config_json=?1, config_hash=?2 WHERE id=?3",
                    params![raw, digest(raw.as_bytes()), id.to_string()],
                )
                .unwrap();
        }
        for _ in 0..2 {
            let storage = Storage::open(&db, &blobs).unwrap();
            let record = storage.get_model_record(id).unwrap();
            let config: Value = serde_json::from_str(&record.model.config_json).unwrap();
            assert_eq!(record.model.revision, 2);
            assert_eq!(config["imageCapability"]["profile"]["revision"], 3);
            assert_eq!(
                config["imageCapability"]["resolution"]["parameter"],
                "image_size"
            );
            assert_eq!(
                config["imageCapability"]["resolution"]["options"],
                json!([{"value":"1K"},{"value":"2K"},{"value":"4K"}])
            );
            assert_eq!(
                record.config_hash,
                digest(record.model.config_json.as_bytes())
            );
        }
    }

    #[test]
    fn new_models_persist_official_ratios_and_aliases_without_revision_churn() {
        let directory = tempfile::tempdir().unwrap();
        let db = directory.path().join("model.db");
        let blobs = directory.path().join("blobs");
        let mut saved = Vec::new();
        {
            let storage = Storage::open(&db, &blobs).unwrap();
            for (model_id, count) in [
                ("z-image-turbo", 8),
                ("a2e:zimage", 8),
                ("nano-banana", 10),
                ("nano-banana-pro", 10),
                ("nano-banana-2", 10),
                ("other/nano-banana-2-1", 14),
                ("a2e:nano-banana-2-lite-i2i", 10),
                ("a2e-i2i", 8),
            ] {
                let model = storage
                    .create_model("custom_image", model_id, model_id, "{}")
                    .unwrap();
                let config: Value = serde_json::from_str(&model.config_json).unwrap();
                assert_eq!(
                    config["imageCapability"]["sizes"].as_array().unwrap().len(),
                    count
                );
                assert_eq!(config["imageCapability"]["modelId"], model_id);
                assert!(config["imageCapability"]["profile"].is_object());
                saved.push(model);
            }
        }
        for _ in 0..2 {
            let storage = Storage::open(&db, &blobs).unwrap();
            for expected in &saved {
                let actual = storage.get_model_record(expected.id).unwrap();
                assert_eq!(actual.model.config_json, expected.config_json);
                assert_eq!(actual.model.revision, expected.revision);
                assert_eq!(actual.config_hash, digest(expected.config_json.as_bytes()));
            }
        }
    }

    #[test]
    fn image_profiles_persist_across_gateways_edits_and_reopening() {
        let directory = tempfile::tempdir().unwrap();
        let db = directory.path().join("model.db");
        let blobs = directory.path().join("blobs");
        let id;
        {
            let storage = Storage::open(&db, &blobs).unwrap();
            let model = storage
                .create_model(
                    "custom_image",
                    "vendor:seedream-5.0",
                    "Other gateway",
                    r#"{"protocol":"openai_images","baseUrl":"https://gateway.example/v1"}"#,
                )
                .unwrap();
            let config: Value = serde_json::from_str(&model.config_json).unwrap();
            assert_eq!(
                config["imageCapability"]["sizes"].as_array().unwrap().len(),
                8
            );
            assert_eq!(
                config["imageCapability"]["profile"]["model"],
                "seedream-5.0"
            );
            id = model.id;
            let record = storage
                .update_model_with_connection(
                    id,
                    1,
                    "custom_image",
                    "second/flux-2-pro",
                    "Other gateway",
                    &model.config_json,
                    None,
                )
                .unwrap();
            let config: Value = serde_json::from_str(&record.model.config_json).unwrap();
            assert_eq!(
                config["imageCapability"]["sizes"].as_array().unwrap().len(),
                7
            );
            assert_eq!(config["imageCapability"]["modelId"], "second/flux-2-pro");
            assert_eq!(
                record.config_hash,
                digest(record.model.config_json.as_bytes())
            );
        }
        let storage = Storage::open(&db, &blobs).unwrap();
        let record = storage.get_model_record(id).unwrap();
        assert_eq!(record.model.revision, 2);
        let config: Value = serde_json::from_str(&record.model.config_json).unwrap();
        assert_eq!(
            config["imageCapability"]["sizes"].as_array().unwrap().len(),
            7
        );
    }

    #[test]
    fn legacy_square_upgrade_is_atomic_idempotent_and_preserves_manual_limits() {
        let directory = tempfile::tempdir().unwrap();
        let db = directory.path().join("model.db");
        let blobs = directory.path().join("blobs");
        let mut old = renovel_capabilities::images::official_image_capability("a2e").unwrap();
        old.sizes.truncate(1);
        old.profile = None;
        old.evidence = "ai2api-reviewed-2026-10-24".into();
        let legacy = json!({"protocol":"openai_images", "generationModelId":"a2e", "editModelId":"a2e:i2i", "imageCapability":old});
        let id;
        let manual_id;
        {
            let storage = Storage::open(&db, &blobs).unwrap();
            id = storage
                .create_model_with_connection(
                    "custom_image",
                    "a2e",
                    "Legacy",
                    "{}",
                    Some("fixture-reference"),
                )
                .unwrap()
                .model
                .id;
            storage
                .lock()
                .unwrap()
                .execute(
                    "UPDATE models SET config_json=?1, config_hash=?2 WHERE id=?3",
                    params![
                        legacy.to_string(),
                        digest(legacy.to_string().as_bytes()),
                        id.to_string()
                    ],
                )
                .unwrap();
            let mut manual = legacy.clone();
            manual["imageCapability"]["evidence"] = json!("manual-reviewed");
            manual_id = storage
                .create_model("custom_image", "a2e", "Manual", &manual.to_string())
                .unwrap()
                .id;
        }
        for _ in 0..2 {
            let storage = Storage::open(&db, &blobs).unwrap();
            let record = storage.get_model_record(id).unwrap();
            let config: Value = serde_json::from_str(&record.model.config_json).unwrap();
            assert_eq!(record.model.revision, 2);
            assert_eq!(record.credential_ref.as_deref(), Some("fixture-reference"));
            assert_eq!(config["generationModelId"], "a2e");
            assert_eq!(config["editModelId"], "a2e:i2i");
            assert_eq!(
                config["imageCapability"]["sizes"].as_array().unwrap().len(),
                8
            );
            assert_eq!(
                record.config_hash,
                digest(record.model.config_json.as_bytes())
            );
            let manual = storage.get_model_record(manual_id).unwrap();
            assert_eq!(manual.model.revision, 1);
            assert_eq!(serde_json::from_str::<Value>(&manual.model.config_json).unwrap()["imageCapability"]["sizes"].as_array().unwrap().len(), 1);
        }
    }
}
