//! Evidence-based image discovery. Vision input is not evidence of image output.

use std::collections::HashSet;

pub use renovel_capabilities::images::{ImageCapability, ImageSizePreset};
use renovel_capabilities::images::{official_image_capability, refreshed_image_capability};
use serde_json::Value;

use crate::{ModelInfo, ProviderError};

pub fn supported_image_sizes() -> Vec<ImageSizePreset> {
    [
        ("1:1", 1024, 1024),
        ("3:2", 1536, 1024),
        ("2:3", 1024, 1536),
        ("4:3", 1536, 1152),
        ("3:4", 1152, 1536),
        ("16:9", 1536, 864),
        ("9:16", 864, 1536),
    ]
    .into_iter()
    .map(|(ratio, width, height)| ImageSizePreset {
        ratio: ratio.to_owned(),
        size: format!("{width}x{height}"),
        width,
        height,
    })
    .collect()
}

/// Resolve only explicit image-output metadata or the reviewed gateway registry.
/// Unknown IDs are intentionally absent; their names are never substring-matched.
pub fn image_capability(model_id: &str, metadata: Option<&Value>) -> Option<ImageCapability> {
    if let Some(capability) = refreshed_image_capability(model_id, metadata) {
        return Some(capability);
    }
    if let Some(metadata) = metadata {
        if let Some(capability) = metadata_capability(model_id, metadata) {
            return Some(capability);
        }
        if [
            "output_modalities",
            "outputModalities",
            "image_generation",
            "imageGeneration",
            "image_edit",
            "imageEdit",
            "generationModelId",
            "editModelId",
        ]
        .iter()
        .any(|key| metadata.get(*key).is_some())
        {
            // Explicit current metadata takes precedence even when it says the
            // model no longer supports image output.
            return None;
        }
    }
    registered_capability(model_id)
}

/// Resolve user-selected endpoint IDs verbatim. The registry identifies image
/// models and limits; its gateway-specific companion IDs are never selections.
pub fn image_capability_for_config(
    model_id: &str,
    config: &Value,
) -> Result<ImageCapability, ProviderError> {
    let metadata = config.get("imageCapability").filter(|metadata| {
        metadata
            .get("modelId")
            .and_then(Value::as_str)
            .is_none_or(|id| id == model_id)
    });
    let mut capability = image_capability(model_id, metadata).ok_or_else(|| {
        ProviderError::InvalidRequest(
            "image model capabilities must be explicitly configured".to_owned(),
        )
    })?;
    let generation = configured_operation(config, "generationModelId", Some(model_id))?;
    let edit = configured_operation(
        config,
        "editModelId",
        capability.edit_model_id.as_ref().and(generation.as_deref()),
    )?;
    if edit.as_deref().is_some_and(|id| {
        official_image_capability(id).is_some_and(|profile| profile.edit_model_id.is_none())
    }) {
        return Err(ProviderError::InvalidRequest(
            "selected image model supports text-to-image generation only".to_owned(),
        ));
    }
    if generation.is_none() && edit.is_none() {
        return Err(ProviderError::InvalidRequest(
            "at least one image operation must remain enabled".to_owned(),
        ));
    }
    let mut selected_limits = Vec::new();
    for selected in [generation.as_deref(), edit.as_deref()]
        .into_iter()
        .flatten()
    {
        let known_binding = selected == capability.model_id
            || capability.generation_model_id.as_deref() == Some(selected)
            || capability.edit_model_id.as_deref() == Some(selected);
        selected_limits.push(if known_binding {
            capability.clone()
        } else {
            // A newly selected model must not inherit another model's extra
            // dimensions or reference limit merely because the old metadata survived.
            image_capability(selected, None).unwrap_or_else(|| {
                self::capability(
                    selected,
                    Some(selected.to_owned()),
                    Some(selected.to_owned()),
                    1,
                    "explicit-operation-conservative-limits",
                )
            })
        });
    }
    let first = &selected_limits[0];
    capability.sizes = first
        .sizes
        .iter()
        .filter(|size| {
            selected_limits
                .iter()
                .all(|limits| limits.sizes.iter().any(|other| other.size == size.size))
        })
        .cloned()
        .collect();
    capability.accepted_media_types = first
        .accepted_media_types
        .iter()
        .filter(|media| {
            selected_limits
                .iter()
                .all(|limits| limits.accepted_media_types.contains(media))
        })
        .cloned()
        .collect();
    capability.resolution = first.resolution.clone().and_then(|mut resolution| {
        resolution.options.retain_mut(|option| {
            let mut sizes: Vec<_> = capability
                .sizes
                .iter()
                .filter(|size| {
                    option
                        .sizes
                        .as_ref()
                        .is_none_or(|values| values.contains(&size.size))
                })
                .map(|size| size.size.clone())
                .collect();
            for limits in &selected_limits {
                let Some(other) = limits
                    .resolution
                    .as_ref()
                    .filter(|r| r.parameter == resolution.parameter)
                    .and_then(|r| r.options.iter().find(|o| o.value == option.value))
                else {
                    return false;
                };
                sizes.retain(|size| {
                    other
                        .sizes
                        .as_ref()
                        .is_none_or(|values| values.contains(size))
                });
            }
            if sizes.is_empty() {
                return false;
            }
            option.sizes = (sizes.len() != capability.sizes.len()).then_some(sizes);
            true
        });
        (!resolution.options.is_empty()).then_some(resolution)
    });
    let conservative_reference_limit = edit.is_some()
        && (selected_limits.last().unwrap().max_references == 0
            || selected_limits
                .last()
                .unwrap()
                .evidence
                .contains("conservative"));
    capability.max_references = if edit.is_some() {
        selected_limits.last().unwrap().max_references.max(1)
    } else {
        0
    };
    capability.generation_model_id = generation;
    capability.edit_model_id = edit;
    capability.evidence = format!(
        "{};user-selected-operation-ids;reference-limit-{}",
        capability.evidence,
        if conservative_reference_limit {
            "conservative"
        } else {
            "reviewed"
        }
    );
    if capability.sizes.is_empty() || capability.accepted_media_types.is_empty() {
        return Err(ProviderError::InvalidRequest(
            "selected image models have no common supported sizes or image media types".to_owned(),
        ));
    }
    Ok(capability)
}

fn configured_operation(
    config: &Value,
    field: &str,
    fallback: Option<&str>,
) -> Result<Option<String>, ProviderError> {
    let Some(value) = config.get(field) else {
        return Ok(fallback.map(str::to_owned));
    };
    if value.is_null() {
        return Ok(None);
    }
    let selected = value
        .as_str()
        .ok_or_else(|| {
            ProviderError::InvalidRequest(format!("{field} must be a model ID or null"))
        })?
        .trim();
    Ok((!selected.is_empty()).then(|| selected.to_owned()))
}

pub(crate) fn model_capability_metadata(item: &Value) -> Option<Value> {
    let capabilities = item.get("capabilities").filter(|value| !value.is_null());
    let mut fields = capabilities
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for key in [
        "output_modalities",
        "outputModalities",
        "image_generation",
        "imageGeneration",
        "image_edit",
        "imageEdit",
        "generationModelId",
        "editModelId",
        "maxReferenceImages",
        "maxReferences",
        "max_references",
    ] {
        if let Some(value) = item.get(key) {
            fields
                .entry(key.to_owned())
                .or_insert_with(|| value.clone());
        }
    }
    if fields.is_empty() {
        capabilities.cloned()
    } else {
        Some(Value::Object(fields))
    }
}

/// Keep the provider's real IDs, including explicit edit-only entries. Companion
/// IDs are advertised only when the current catalog also contains them.
pub fn filter_image_models(models: Vec<ModelInfo>) -> Vec<ModelInfo> {
    let ids: HashSet<_> = models.iter().map(|model| model.id.clone()).collect();
    models
        .into_iter()
        .filter_map(|mut model| {
            let mut capability = image_capability(&model.id, model.capabilities.as_ref())?;
            capability.generation_model_id =
                capability.generation_model_id.filter(|id| ids.contains(id));
            capability.edit_model_id = capability.edit_model_id.filter(|id| ids.contains(id));
            model.capabilities = serde_json::to_value(capability).ok();
            Some(model)
        })
        .collect()
}

fn registered_capability(model_id: &str) -> Option<ImageCapability> {
    if let Some(capability) = official_image_capability(model_id) {
        return Some(capability);
    }
    // These are independent bindings, not a suffix inference rule. New model
    // IDs require metadata or another reviewed registry entry.
    const PAIRS: &[(&str, &str, &str, usize)] = &[
        ("openai-codex-oauth", "gpt-image-2", "gpt-image-2-i2i", 16),
        (
            "openai-codex-oauth",
            "gpt-image-2.5-sunburst",
            "gpt-image-2.5-sunburst-i2i",
            16,
        ),
        (
            "openai-codex-oauth",
            "gpt-image-2.5-flare",
            "gpt-image-2.5-flare-i2i",
            16,
        ),
        (
            "grok-cli-oauth",
            "grok-imagine-image",
            "grok-imagine-image-i2i",
            3,
        ),
        (
            "grok-cli-oauth",
            "grok-imagine-image-quality",
            "grok-imagine-image-quality-i2i",
            3,
        ),
    ];
    for &(provider, generation, edit, max_references) in PAIRS {
        let generation_full = if generation.is_empty() {
            provider.to_owned()
        } else {
            format!("{provider}:{generation}")
        };
        let edit_full = format!("{provider}:{edit}");
        let is_full = model_id == generation_full || model_id == edit_full;
        let is_bare = !generation.is_empty() && (model_id == generation || model_id == edit);
        if !is_full && !is_bare {
            continue;
        }
        let mut result = capability(
            model_id,
            Some(if is_full {
                generation_full
            } else {
                generation.to_owned()
            }),
            Some(if is_full { edit_full } else { edit.to_owned() }),
            max_references,
            "ai2api-reviewed-2026-10-24",
        );
        if provider == "openai-codex-oauth" {
            result.sizes = supported_image_sizes();
        }
        return Some(result);
    }
    let bare = match model_id {
        "grok-imagine-image-pro" | "grok-cli-oauth:grok-imagine-image-pro" => true,
        "gemini-3.1-flash-image" | "gemini-antigravity:gemini-3.1-flash-image" => true,
        _ => false,
    };
    bare.then(|| {
        capability(
            model_id,
            Some(model_id.to_owned()),
            None,
            0,
            "ai2api-reviewed-2026-10-24",
        )
    })
}

fn metadata_capability(model_id: &str, metadata: &Value) -> Option<ImageCapability> {
    // Also accept our own normalized capability document on saved model DTOs.
    if let Ok(mut capability) = serde_json::from_value::<ImageCapability>(metadata.clone()) {
        if capability.model_id == model_id
            && (capability.generation_model_id.is_some() || capability.edit_model_id.is_some())
            && capability.max_references <= 16
            && (capability.edit_model_id.is_none() || capability.max_references > 0)
            && [&capability.generation_model_id, &capability.edit_model_id]
                .into_iter()
                .flatten()
                .all(|id| !id.trim().is_empty())
            && !capability.sizes.is_empty()
            && capability.valid_resolution_capability()
            && capability.sizes.iter().all(|size| {
                (256..=4096).contains(&size.width)
                    && (256..=4096).contains(&size.height)
                    && ((size.width % 8 == 0 && size.height % 8 == 0)
                        || official_image_capability(model_id)
                            .is_some_and(|profile| profile.sizes.contains(size)))
                    && size.size == format!("{}x{}", size.width, size.height)
            })
            && !capability.accepted_media_types.is_empty()
            && capability
                .accepted_media_types
                .iter()
                .all(|media| matches!(media.as_str(), "image/png" | "image/jpeg" | "image/webp"))
        {
            if capability.profile.is_none() && !capability.evidence.starts_with("ai2api-reviewed-")
            {
                capability.evidence = if capability.evidence.contains("conservative") {
                    "explicit-provider-metadata;reference-limit-conservative"
                } else {
                    "explicit-provider-metadata"
                }
                .to_owned();
            }
            return Some(capability);
        }
    }
    let has_image_output = ["output_modalities", "outputModalities"]
        .into_iter()
        .filter_map(|key| metadata.get(key).and_then(Value::as_array))
        .any(|values| values.iter().any(|value| value.as_str() == Some("image")))
        || metadata.get("image_generation").and_then(Value::as_bool) == Some(true)
        || metadata.get("imageGeneration").and_then(Value::as_bool) == Some(true);
    let supports_edit = metadata.get("image_edit").and_then(Value::as_bool) == Some(true)
        || metadata.get("imageEdit").and_then(Value::as_bool) == Some(true);
    if !has_image_output && !supports_edit {
        return None;
    }
    let string = |key: &str| {
        metadata
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let supplied_reference_limit = metadata
        .get("maxReferenceImages")
        .or_else(|| metadata.get("maxReferences"))
        .or_else(|| metadata.get("max_references"))
        .and_then(Value::as_u64);
    let max_references = supplied_reference_limit.unwrap_or(1).clamp(1, 16) as usize;
    let mut result = capability(
        model_id,
        has_image_output
            .then(|| string("generationModelId").unwrap_or_else(|| model_id.to_owned())),
        supports_edit.then(|| string("editModelId").unwrap_or_else(|| model_id.to_owned())),
        if supports_edit { max_references } else { 0 },
        if supports_edit && supplied_reference_limit.is_none() {
            "explicit-provider-metadata;reference-limit-conservative"
        } else {
            "explicit-provider-metadata"
        },
    );
    if metadata.get("sizes").is_none()
        && let Some(profile) = official_image_capability(model_id)
    {
        result.sizes = profile.sizes;
        result.profile = profile.profile;
        result.resolution = profile.resolution;
    }
    if let Some(resolution) = metadata.get("resolution") {
        result.resolution = if resolution.is_null() {
            None
        } else {
            Some(serde_json::from_value(resolution.clone()).ok()?)
        };
    }
    if !result.valid_resolution_capability() {
        return None;
    }
    Some(result)
}

fn capability(
    model_id: &str,
    generation: Option<String>,
    edit: Option<String>,
    max_references: usize,
    evidence: &str,
) -> ImageCapability {
    ImageCapability {
        model_id: model_id.to_owned(),
        generation_model_id: generation,
        edit_model_id: edit,
        max_references,
        sizes: supported_image_sizes().into_iter().take(1).collect(),
        accepted_media_types: ["image/png", "image/jpeg", "image/webp"]
            .map(str::to_owned)
            .to_vec(),
        evidence: evidence.to_owned(),
        profile: None,
        resolution: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn providerless_a2e_catalog_keeps_all_new_models_and_real_operation_ids() {
        let ids = [
            "a2e",
            "a2e-i2i",
            "z-image-turbo",
            "nano-banana",
            "nano-banana-i2i",
            "nano-banana-pro",
            "nano-banana-pro-i2i",
            "nano-banana-2",
            "nano-banana-2-i2i",
            "nano-banana-2-1",
            "nano-banana-2-1-i2i",
            "nano-banana-2-lite",
            "nano-banana-2-lite-i2i",
        ];
        let catalog = filter_image_models(
            ids.iter()
                .map(|id| ModelInfo {
                    id: (*id).into(),
                    display_name: None,
                    owned_by: Some("a2e".into()),
                    capabilities: None,
                })
                .collect(),
        );
        assert_eq!(catalog.len(), ids.len());
        for model in catalog {
            let capability = image_capability(&model.id, model.capabilities.as_ref()).unwrap();
            assert!(capability.sizes.iter().any(|s| s.ratio == "2:3"));
            assert!(
                capability
                    .generation_model_id
                    .as_ref()
                    .is_some_and(|id| ids.contains(&id.as_str()))
            );
            if model.id == "z-image-turbo" {
                assert!(capability.edit_model_id.is_none());
            } else {
                assert!(
                    capability
                        .edit_model_id
                        .as_ref()
                        .is_some_and(|id| ids.contains(&id.as_str()))
                );
            }
        }
        let saved = image_capability_for_config(
            "nano-banana-2-1",
            &json!({"generationModelId":"nano-banana-2-1", "editModelId":"nano-banana-2-1-i2i"}),
        )
        .unwrap();
        assert_eq!(saved.max_references, 10);
        assert_eq!(saved.sizes.len(), 14);
        let old = image_capability_for_config("a2e:nano-banana-2-1", &json!({"generationModelId":"a2e:nano-banana-2-1", "editModelId":"a2e:nano-banana-2-1-i2i"})).unwrap();
        assert_eq!(old.sizes, saved.sizes);
        assert_eq!(
            old.edit_model_id.as_deref(),
            Some("a2e:nano-banana-2-1-i2i")
        );
    }

    #[test]
    fn zimage_cannot_default_or_explicitly_bind_to_unsupported_editing() {
        for id in ["z-image-turbo", "a2e:zimage", "relay/z-image"] {
            let saved = image_capability_for_config(id, &json!({})).unwrap();
            assert_eq!(saved.sizes.len(), 8);
            assert!(saved.edit_model_id.is_none());
            assert_eq!(saved.max_references, 0);
            assert!(image_capability_for_config(id, &json!({"editModelId":id})).is_err());
        }
    }

    #[test]
    fn official_profiles_survive_saved_metadata_and_respect_gateway_limits() {
        let name = "another:qwen-image-3.0-pro";
        let full = image_capability(name, None).unwrap();
        let config = json!({"imageCapability":full,"generationModelId":name,"editModelId":null});
        let effective = image_capability_for_config(name, &config).unwrap();
        assert_eq!(effective.sizes.len(), 15);
        assert!(effective.sizes.iter().any(|s| s.size == "1365x2048"));
        assert_eq!(effective.generation_model_id.as_deref(), Some(name));
        assert_eq!(effective.max_references, 0);

        let mut explicit = full;
        explicit.sizes.truncate(1);
        explicit.profile = None;
        explicit.resolution = None;
        explicit.evidence = "gateway-limits".into();
        assert_eq!(
            image_capability(name, Some(&json!(explicit)))
                .unwrap()
                .sizes
                .len(),
            1
        );
        assert!(image_capability(name, Some(&json!({"output_modalities":["text"]}))).is_none());
        assert_eq!(
            image_capability(name, Some(&json!({"image_generation":true})))
                .unwrap()
                .sizes
                .len(),
            15
        );
    }

    #[test]
    fn seven_gpt_sizes_are_exact_and_legal_for_both_operations() {
        let profile = image_capability("openai-codex-oauth:gpt-image-2", None).unwrap();
        assert_eq!(
            profile.edit_model_id.as_deref(),
            Some("openai-codex-oauth:gpt-image-2-i2i")
        );
        assert_eq!(profile.max_references, 16);
        assert_eq!(profile.sizes.len(), 7);
        for size in profile.sizes {
            assert_eq!(size.width % 16, 0);
            assert_eq!(size.height % 16, 0);
            assert!((655_360..=8_294_400).contains(&(size.width * size.height)));
        }
    }

    #[test]
    fn mixed_catalog_filters_output_and_never_guesses_suffixes() {
        let entries = [
            "gpt-5",
            "qwen2.5-vl",
            "some-image-looking-name",
            "gpt-image-2",
            "gpt-image-2-i2i",
        ]
        .into_iter()
        .map(|id| ModelInfo {
            id: id.to_owned(),
            display_name: None,
            owned_by: None,
            capabilities: None,
        })
        .collect();
        let filtered = filter_image_models(entries);
        assert_eq!(filtered.len(), 2);
        assert!(image_capability("some-image-looking-name-i2i", None).is_none());
        assert!(
            image_capability(
                "vision",
                Some(&json!({"input_modalities":["text","image"],"output_modalities":["text"]}))
            )
            .is_none()
        );
        assert!(
            image_capability("custom", Some(&json!({"output_modalities":["image"]}))).is_some()
        );
    }

    #[test]
    fn missing_companion_is_not_advertised_as_available() {
        let listed = filter_image_models(vec![ModelInfo {
            id: "gpt-image-2".to_owned(),
            display_name: None,
            owned_by: None,
            capabilities: None,
        }]);
        assert!(listed[0].capabilities.as_ref().unwrap()["editModelId"].is_null());
    }

    #[test]
    fn reviewed_gpt_25_variants_survive_the_mixed_catalog_without_changing_ids() {
        let ids = [
            "gpt-5",
            "openai-codex-oauth:gpt-image-2.5-sunburst",
            "openai-codex-oauth:gpt-image-2.5-sunburst-i2i",
            "openai-codex-oauth:gpt-image-2.5-flare",
            "openai-codex-oauth:gpt-image-2.5-flare-i2i",
        ];
        let catalog = filter_image_models(
            ids.into_iter()
                .map(|id| ModelInfo {
                    id: id.to_owned(),
                    display_name: None,
                    owned_by: None,
                    capabilities: None,
                })
                .collect(),
        );
        assert_eq!(
            catalog
                .iter()
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>(),
            ids[1..]
        );
        for model in catalog {
            let capability = image_capability(&model.id, model.capabilities.as_ref()).unwrap();
            assert_eq!(capability.max_references, 16);
            assert_eq!(capability.sizes.len(), 7);
        }
        assert!(image_capability("gpt-imagine-2.5", None).is_none());
    }

    #[test]
    fn explicit_negative_metadata_overrides_registry_and_top_level_metadata_is_retained() {
        assert!(
            image_capability("gpt-image-2", Some(&json!({"output_modalities":["text"]}))).is_none()
        );
        let metadata = model_capability_metadata(&json!({"id":"new-model","output_modalities":["image"],"input_modalities":["text"],"unrelated":"ignored"})).unwrap();
        assert!(metadata.get("unrelated").is_none());
        assert!(image_capability("new-model", Some(&metadata)).is_some());
        let metadata = model_capability_metadata(
            &json!({"id":"new-model","capabilities":{"vision":true},"output_modalities":["image"]}),
        )
        .unwrap();
        assert!(image_capability("new-model", Some(&metadata)).is_some());
        let metadata = model_capability_metadata(&json!({"id":"gpt-image-2","capabilities":{"vision":true},"output_modalities":["text"]})).unwrap();
        assert!(image_capability("gpt-image-2", Some(&metadata)).is_none());
        let metadata = model_capability_metadata(&json!({"id":"same-id-editor","output_modalities":["image"],"imageEdit":true,"maxReferenceImages":4})).unwrap();
        let configured =
            image_capability_for_config("same-id-editor", &json!({"imageCapability":metadata}))
                .unwrap();
        assert_eq!(configured.max_references, 4);
        assert!(!configured.evidence.contains("conservative"));
        let unknown_limit = image_capability(
            "same-id-editor",
            Some(&json!({"output_modalities":["image"],"imageEdit":true})),
        )
        .unwrap();
        let reopened = image_capability_for_config(
            "same-id-editor",
            &json!({"imageCapability":unknown_limit}),
        )
        .unwrap();
        assert_eq!(reopened.max_references, 1);
        assert!(reopened.evidence.contains("reference-limit-conservative"));
    }

    #[test]
    fn selected_operation_ids_are_preserved_and_can_disable_editing() {
        let config = json!({"generationModelId":"gpt-image-2","editModelId":"gpt-image-2-i2i"});
        assert_eq!(
            image_capability_for_config("gpt-image-2", &config)
                .unwrap()
                .max_references,
            16
        );
        let disabled =
            image_capability_for_config("gpt-image-2", &json!({"editModelId":null})).unwrap();
        assert!(disabled.edit_model_id.is_none());
        assert_eq!(disabled.max_references, 0);
        let custom_edit = image_capability_for_config(
            "gpt-image-2",
            &json!({"editModelId":"another-provider-original-id"}),
        )
        .unwrap();
        assert_eq!(
            custom_edit.edit_model_id.as_deref(),
            Some("another-provider-original-id")
        );
        assert_eq!(custom_edit.max_references, 1);
        assert_eq!(custom_edit.sizes.len(), 1);
        let same_id = image_capability_for_config(
            "gpt-image-2",
            &json!({"generationModelId":"gpt-image-2","editModelId":"gpt-image-2"}),
        )
        .unwrap();
        assert_eq!(same_id.generation_model_id, same_id.edit_model_id);
        assert_eq!(same_id.sizes.len(), 7);
        let defaults = image_capability_for_config("gpt-image-2", &json!({})).unwrap();
        assert_eq!(defaults.edit_model_id.as_deref(), Some("gpt-image-2"));
        assert!(image_capability_for_config("gpt-image-2", &json!({"editModelId":42})).is_err());
        assert!(
            image_capability_for_config(
                "gpt-image-2",
                &json!({"generationModelId":"","editModelId":""})
            )
            .is_err()
        );
        let custom = capability(
            "custom",
            Some("custom-generation".into()),
            Some("custom-edit".into()),
            2,
            "manual-reviewed",
        );
        assert!(image_capability_for_config("custom", &json!({"imageCapability":custom,"generationModelId":"custom-generation","editModelId":"custom-edit"})).is_ok());
        let mut invalid = image_capability("gpt-image-2", None).unwrap();
        invalid.max_references = 0;
        assert!(
            image_capability("gpt-image-2", Some(&serde_json::to_value(invalid).unwrap()))
                .is_none()
        );
    }
}
