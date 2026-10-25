//! Official image profiles shared by discovery and durable model configuration.
//! Names identify a model, never an endpoint or a credential. Raw IDs stay intact.

use serde::{Deserialize, Serialize};
use serde_json::Value;

mod resolution;
pub use resolution::{
    ImageResolutionCapability, ImageResolutionOption, ImageResolutionParameter, resolution_rank,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageSizePreset {
    pub ratio: String,
    pub size: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageProfileSource {
    pub model: String,
    pub revision: u32,
    pub checked_at: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageCapability {
    pub model_id: String,
    pub generation_model_id: Option<String>,
    pub edit_model_id: Option<String>,
    pub max_references: usize,
    pub sizes: Vec<ImageSizePreset>,
    pub accepted_media_types: Vec<String>,
    pub evidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<ImageProfileSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<ImageResolutionCapability>,
}

pub fn image_sizes(values: &[(&str, u32, u32)]) -> Vec<ImageSizePreset> {
    values
        .iter()
        .map(|&(ratio, width, height)| ImageSizePreset {
            ratio: ratio.to_owned(),
            size: format!("{width}x{height}"),
            width,
            height,
        })
        .collect()
}

const COMMON_SIZES: &[(&str, u32, u32)] = &[
    ("1:1", 1024, 1024),
    ("3:2", 1536, 1024),
    ("2:3", 1024, 1536),
    ("4:3", 1536, 1152),
    ("3:4", 1152, 1536),
    ("16:9", 1536, 864),
    ("9:16", 864, 1536),
    ("21:9", 2016, 864),
];
// Pixel presets carry the documented ratio through OpenAI's `size` field;
// they do not select Nano Banana's independent image_size resolution tier.
const NANO_EXTRA_SIZES: &[(&str, u32, u32)] = &[("4:5", 1024, 1280), ("5:4", 1280, 1024)];
const NANO_21_EXTRA_SIZES: &[(&str, u32, u32)] = &[
    ("1:4", 512, 2048),
    ("4:1", 2048, 512),
    ("1:8", 256, 2048),
    ("8:1", 2048, 256),
];
const QWEN_1K: &[(&str, u32, u32)] = &[
    ("1:1", 1024, 1024),
    ("3:2", 1328, 880),
    ("2:3", 880, 1328),
    ("4:3", 1152, 864),
    ("3:4", 864, 1152),
    ("16:9", 1280, 720),
    ("9:16", 720, 1280),
    ("21:9", 1512, 648),
];
const QWEN_2K: &[(&str, u32, u32)] = &[
    ("1:1", 2048, 2048),
    ("3:2", 2048, 1365),
    ("2:3", 1365, 2048),
    ("4:3", 2048, 1536),
    ("3:4", 1536, 2048),
    ("16:9", 2048, 1152),
    ("9:16", 1152, 2048),
];

/// Exact reviewed names, with an optional gateway namespace. No substring or
/// fuzzy version matching: seedream-5.0-test is not seedream-5.0.
pub fn official_image_capability(model_id: &str) -> Option<ImageCapability> {
    let (prefix, name) = model_id
        .rsplit_once([':', '/'])
        .map_or(("", model_id), |(p, n)| (&model_id[..p.len() + 1], n));
    let (generation, edit, references, guide) = match name {
        "a2e" | "a2e-i2i" if prefix.is_empty() => ("a2e", Some("a2e-i2i"), 2, "text-to-image-api"),
        "i2i" if prefix == "a2e:" => ("a2e", Some("a2e:i2i"), 2, "text-to-image-api"),
        "i2i" if prefix.is_empty() => ("a2e", Some("i2i"), 2, "text-to-image-api"),
        "seedream-4.5" | "seedream-4.5-i2i" => (
            "seedream-4.5",
            Some("seedream-4.5-i2i"),
            2,
            "text-to-image-api",
        ),
        "seedream-5.0" | "seedream-5.0-i2i" => (
            "seedream-5.0",
            Some("seedream-5.0-i2i"),
            2,
            "text-to-image-api",
        ),
        "seedream-5.0-pro" | "seedream-5.0-pro-i2i" => (
            "seedream-5.0-pro",
            Some("seedream-5.0-pro-i2i"),
            10,
            "text-to-image-api",
        ),
        "wan2.6-image" | "wan2.6-image-i2i" => (
            "wan2.6-image",
            Some("wan2.6-image-i2i"),
            4,
            "wan-2-6-image-api",
        ),
        "wan2.7-image" | "wan2.7-image-i2i" => (
            "wan2.7-image",
            Some("wan2.7-image-i2i"),
            9,
            "wan-2-7-image-api",
        ),
        "wan2.7-image-pro" | "wan2.7-image-pro-i2i" => (
            "wan2.7-image-pro",
            Some("wan2.7-image-pro-i2i"),
            9,
            "wan-2-7-image-api",
        ),
        "qwen-image-2.0" | "qwen-image-2.0-i2i" => (
            "qwen-image-2.0",
            Some("qwen-image-2.0-i2i"),
            3,
            "qwen-image-api",
        ),
        "qwen-image-2.0-pro" | "qwen-image-2.0-pro-i2i" => (
            "qwen-image-2.0-pro",
            Some("qwen-image-2.0-pro-i2i"),
            3,
            "qwen-image-api",
        ),
        "qwen-image-3.0" | "qwen-image-3.0-i2i" => (
            "qwen-image-3.0",
            Some("qwen-image-3.0-i2i"),
            3,
            "qwen-image-api",
        ),
        "qwen-image-3.0-pro" | "qwen-image-3.0-pro-i2i" => (
            "qwen-image-3.0-pro",
            Some("qwen-image-3.0-pro-i2i"),
            3,
            "qwen-image-api",
        ),
        "kling-image-3.0" | "kling-image-3.0-i2i" => (
            "kling-image-3.0",
            Some("kling-image-3.0-i2i"),
            1,
            "kling-image-api",
        ),
        "flux-2-pro" | "flux-2-pro-i2i" => ("flux-2-pro", Some("flux-2-pro-i2i"), 8, "flux-2-api"),
        "z-image-turbo" | "zimage" | "zimage-turbo" | "z-image" => {
            (name, None, 0, "text-to-image-api")
        }
        "nano-banana" | "nano-banana-i2i" => {
            ("nano-banana", Some("nano-banana-i2i"), 4, "nano-banana-api")
        }
        "nano-banana-pro" | "nano-banana-pro-i2i" => (
            "nano-banana-pro",
            Some("nano-banana-pro-i2i"),
            4,
            "nano-banana-api",
        ),
        "nano-banana-2" | "nano-banana-2-i2i" => (
            "nano-banana-2",
            Some("nano-banana-2-i2i"),
            4,
            "nano-banana-api",
        ),
        "nano-banana-2-1" | "nano-banana-2-1-i2i" => (
            "nano-banana-2-1",
            Some("nano-banana-2-1-i2i"),
            10,
            "nano-banana-api",
        ),
        "nano-banana-2-lite" | "nano-banana-2-lite-i2i" => (
            "nano-banana-2-lite",
            Some("nano-banana-2-lite-i2i"),
            4,
            "nano-banana-api",
        ),
        _ => return None,
    };
    let prefix = if generation == "a2e" { "" } else { prefix };
    let mut sizes = image_sizes(if guide == "qwen-image-api" {
        QWEN_1K
    } else {
        COMMON_SIZES
    });
    if generation == "qwen-image-3.0-pro" {
        sizes.extend(image_sizes(QWEN_2K));
    }
    if generation == "flux-2-pro" {
        sizes.retain(|s| s.ratio != "21:9");
    }
    if guide == "nano-banana-api" {
        sizes.extend(image_sizes(NANO_EXTRA_SIZES));
        if generation == "nano-banana-2-1" {
            sizes.extend(image_sizes(NANO_21_EXTRA_SIZES));
        }
    }
    let mut media = vec!["image/png".into(), "image/jpeg".into()];
    if guide != "kling-image-api" {
        media.push("image/webp".into());
    }
    Some(ImageCapability {
        model_id: model_id.to_owned(),
        generation_model_id: Some(format!("{prefix}{generation}")),
        edit_model_id: edit.map(|edit| format!("{prefix}{edit}")),
        max_references: references,
        sizes,
        resolution: resolution::official_resolution(generation),
        accepted_media_types: media,
        evidence: "official-image-profile-2026-10-25".into(),
        profile: Some(ImageProfileSource {
            model: if references == 0 {
                "z-image-turbo"
            } else {
                generation
            }
            .into(),
            revision: 3,
            checked_at: "2026-10-25".into(),
            url: format!("https://video.a2e.ai/dev/{guide}"),
        }),
    })
}

/// Replace only absent metadata or a recognizable legacy system snapshot.
/// Explicit provider/manual limits, including negative capability declarations,
/// are authoritative. A different model's stale snapshot is never inherited.
pub fn refreshed_image_capability(
    model_id: &str,
    metadata: Option<&Value>,
) -> Option<ImageCapability> {
    let current = official_image_capability(model_id)?;
    let Some(metadata) = metadata.filter(|m| !m.is_null()) else {
        return Some(current);
    };
    if metadata
        .get("modelId")
        .and_then(Value::as_str)
        .is_some_and(|id| id != model_id)
    {
        return Some(current);
    }
    let old: ImageCapability = serde_json::from_value(metadata.clone()).ok()?;
    let legacy_square = old.evidence.starts_with("ai2api-reviewed-2026-10-24")
        && old.sizes == image_sizes(&COMMON_SIZES[..1]);
    let previous_official_profile = old.evidence.starts_with("official-image-profile-")
        && old.profile.as_ref().is_some_and(|source| {
            current.profile.as_ref().is_some_and(|latest| {
                source.model == latest.model
                    && source.revision < latest.revision
                    && source.url == latest.url
            })
        })
        && old.sizes == current.sizes
        && old.resolution.is_none();
    if old.model_id != model_id
        || !(legacy_square || previous_official_profile)
        || old.max_references != current.max_references
        || old.accepted_media_types != current.accepted_media_types
    {
        return None;
    }
    // Preserve the configured operation bindings, including explicitly disabled
    // operations. Only dimensions and their provenance are upgraded.
    Some(ImageCapability {
        sizes: current.sizes,
        profile: current.profile,
        evidence: current.evidence,
        resolution: current.resolution,
        ..old
    })
}

/// Persist profiles in the existing models.config_json column. Returning None
/// leaves byte representation, revisions and sync hashes unchanged.
pub fn normalize_image_model_config(
    provider: &str,
    model_id: &str,
    raw: &str,
) -> Result<Option<String>, serde_json::Error> {
    let mut config: Value = serde_json::from_str(raw)?;
    if provider != "custom_image"
        && config["protocol"] != "openai_images"
        && config["modelKind"] != "image"
    {
        return Ok(None);
    }
    let Some(capability) = refreshed_image_capability(model_id, config.get("imageCapability"))
    else {
        return Ok(None);
    };
    let value = serde_json::to_value(capability)?;
    if config.get("imageCapability") == Some(&value) {
        return Ok(None);
    }
    if let Some(object) = config.as_object_mut() {
        object.insert("imageCapability".into(), value);
    }
    Ok(Some(serde_json::to_string(&config)?))
}

#[cfg(test)]
mod tests;
