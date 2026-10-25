use super::*;
use serde_json::json;

#[test]
fn official_profiles_are_independent_of_gateway_and_keep_real_ids() {
    let names = [
        "seedream-4.5",
        "seedream-5.0",
        "seedream-5.0-pro",
        "wan2.6-image",
        "wan2.7-image",
        "wan2.7-image-pro",
        "qwen-image-2.0",
        "qwen-image-2.0-pro",
        "qwen-image-3.0",
        "qwen-image-3.0-pro",
        "kling-image-3.0",
        "flux-2-pro",
    ];
    for name in names {
        for prefix in ["", "a2e:", "another-gateway:", "vendor/"] {
            for suffix in ["", "-i2i"] {
                let id = format!("{prefix}{name}{suffix}");
                let cap = official_image_capability(&id).unwrap();
                assert_eq!(cap.model_id, id);
                assert_eq!(cap.generation_model_id.unwrap(), format!("{prefix}{name}"));
                assert_eq!(cap.edit_model_id.unwrap(), format!("{prefix}{name}-i2i"));
                assert_eq!(
                    cap.sizes.len(),
                    if name == "flux-2-pro" {
                        7
                    } else if name == "qwen-image-3.0-pro" {
                        15
                    } else {
                        8
                    }
                );
                assert!(cap.sizes.iter().any(|s| s.ratio == "9:16"));
                assert_eq!(cap.profile.unwrap().model, name);
            }
        }
    }
    assert_eq!(
        official_image_capability("a2e:i2i")
            .unwrap()
            .generation_model_id
            .as_deref(),
        Some("a2e")
    );
    for name in [
        "seedream-6.0",
        "seedream-5.0-test",
        "prefix-seedream-5.0",
        "my-image-model",
        "other:i2i",
    ] {
        assert!(official_image_capability(name).is_none());
    }
}

#[test]
fn official_qwen_pixels_and_flux_limits_are_preserved() {
    let qwen = official_image_capability("qwen-image-3.0-pro").unwrap();
    for expected in ["1328x880", "1280x720", "1512x648", "2048x1365", "1365x2048"] {
        assert!(qwen.sizes.iter().any(|s| s.size == expected));
    }
    assert!(
        !official_image_capability("qwen-image-2.0-pro")
            .unwrap()
            .sizes
            .iter()
            .any(|s| s.width == 2048)
    );
    assert!(
        !official_image_capability("flux-2-pro")
            .unwrap()
            .sizes
            .iter()
            .any(|s| s.ratio == "21:9")
    );
    assert_eq!(
        official_image_capability("kling-image-3.0")
            .unwrap()
            .accepted_media_types
            .len(),
        2
    );
}

#[test]
fn only_recognizable_system_defaults_are_upgraded() {
    let id = "a2e:seedream-5.0";
    let mut old = official_image_capability(id).unwrap();
    old.profile = None;
    old.sizes.truncate(1);
    old.evidence = "ai2api-reviewed-2026-10-24".into();
    let mut config = json!({"protocol":"openai_images", "generationModelId":id, "editModelId":null, "imageCapability":old});
    let updated = normalize_image_model_config("custom_image", id, &config.to_string())
        .unwrap()
        .unwrap();
    let saved: Value = serde_json::from_str(&updated).unwrap();
    assert_eq!(
        saved["imageCapability"]["sizes"].as_array().unwrap().len(),
        8
    );
    assert!(saved["editModelId"].is_null());
    assert!(
        normalize_image_model_config("custom_image", id, &updated)
            .unwrap()
            .is_none()
    );
    config["imageCapability"]["evidence"] = json!("manual-reviewed");
    assert!(
        normalize_image_model_config("custom_image", id, &config.to_string())
            .unwrap()
            .is_none()
    );
    assert!(
        normalize_image_model_config("custom", id, "{}")
            .unwrap()
            .is_none()
    );
    assert!(
        normalize_image_model_config(
            "custom_image",
            id,
            r#"{"imageCapability":{"output_modalities":["text"]}}"#
        )
        .unwrap()
        .is_none()
    );
}
