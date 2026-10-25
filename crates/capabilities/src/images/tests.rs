use super::*;
use serde_json::json;

#[test]
fn resolution_defaults_are_effective_minima_and_native_pixels_must_match_the_tier() {
    for (model, values) in [
        ("a2e", vec!["1K", "1080P", "2K"]),
        ("z-image-turbo", vec!["1K", "1080P", "2K"]),
        ("seedream-4.5", vec!["2K", "4K"]),
        ("seedream-5.0", vec!["2K", "3K"]),
        ("seedream-5.0-pro", vec!["1K", "2K"]),
        ("kling-image-3.0", vec!["1K", "2K"]),
        ("flux-2-pro", vec!["1K", "2K"]),
        ("nano-banana-pro", vec!["1K", "2K", "4K"]),
        ("nano-banana-2", vec!["1K", "2K", "4K"]),
        ("nano-banana-2-1", vec!["1K", "2K", "4K"]),
        ("qwen-image-3.0-pro", vec!["1K", "2K"]),
    ] {
        let mut cap = official_image_capability(model).unwrap();
        assert!(cap.valid_resolution_capability());
        assert_eq!(
            cap.resolution
                .as_ref()
                .unwrap()
                .options
                .iter()
                .map(|o| o.value.as_str())
                .collect::<Vec<_>>(),
            values
        );
        cap.resolution.as_mut().unwrap().options.reverse();
        assert_eq!(
            cap.selected_resolution(None, None).unwrap().unwrap().value,
            values[0]
        );
        assert!(cap.selected_resolution(None, Some("8K")).is_err());
    }
    let cap = official_image_capability("qwen-image-3.0-pro-i2i").unwrap();
    assert_eq!(
        cap.selected_resolution(Some("1365x2048"), None)
            .unwrap()
            .unwrap()
            .value,
        "2K"
    );
    assert!(
        cap.selected_resolution(Some("880x1328"), Some("2K"))
            .is_err()
    );
    assert!(
        cap.selected_resolution(Some("1512x648"), Some("2K"))
            .is_err()
    );
    for model in [
        "nano-banana",
        "nano-banana-2-lite",
        "wan2.7-image",
        "qwen-image-3.0",
    ] {
        let cap = official_image_capability(model).unwrap();
        assert!(cap.selected_resolution(None, None).unwrap().is_none());
        assert!(cap.selected_resolution(None, Some("1K")).is_err());
    }
}

#[test]
fn adding_resolution_upgrades_only_unchanged_official_snapshots() {
    for model in ["seedream-4.5", "nano-banana-2-1", "qwen-image-3.0-pro"] {
        let mut old = official_image_capability(model).unwrap();
        old.profile.as_mut().unwrap().revision = 2;
        old.resolution = None;
        let metadata = serde_json::to_value(&old).unwrap();
        let updated = refreshed_image_capability(model, Some(&metadata)).unwrap();
        assert!(updated.resolution.is_some());
        assert_eq!(updated.profile.unwrap().revision, 3);
        old.sizes.truncate(1);
        assert!(
            refreshed_image_capability(model, Some(&serde_json::to_value(old).unwrap())).is_none()
        );
    }
}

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
        "nano-banana",
        "nano-banana-pro",
        "nano-banana-2",
        "nano-banana-2-1",
        "nano-banana-2-lite",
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
                    } else if name == "nano-banana-2-1" {
                        14
                    } else if name.starts_with("nano-banana") {
                        10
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
        "z-image-turbo-i2i",
        "nano-banana-2.1",
        "nano-banana-3",
    ] {
        assert!(official_image_capability(name).is_none());
    }
}

#[test]
fn new_ratio_sets_and_generation_only_aliases_match_documented_limits() {
    for name in [
        "nano-banana",
        "nano-banana-pro",
        "nano-banana-2",
        "nano-banana-2-lite",
        "nano-banana-2-1",
    ] {
        let capability = official_image_capability(name).unwrap();
        let mut expected = vec![
            "1:1", "3:2", "2:3", "4:3", "3:4", "16:9", "9:16", "21:9", "4:5", "5:4",
        ];
        if name == "nano-banana-2-1" {
            expected.extend(["1:4", "4:1", "1:8", "8:1"]);
        }
        assert_eq!(
            capability
                .sizes
                .iter()
                .map(|s| s.ratio.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            capability.max_references,
            if name == "nano-banana-2-1" { 10 } else { 4 }
        );
        for size in capability.sizes {
            let (w, h) = size.ratio.split_once(':').unwrap();
            assert_eq!(
                size.width * h.parse::<u32>().unwrap(),
                size.height * w.parse::<u32>().unwrap()
            );
            assert!((256..=4096).contains(&size.width) && (256..=4096).contains(&size.height));
        }
    }
    for alias in ["z-image-turbo", "zimage", "z-image", "zimage-turbo"] {
        for prefix in ["", "a2e:", "relay/"] {
            let id = format!("{prefix}{alias}");
            let capability = official_image_capability(&id).unwrap();
            assert_eq!(capability.generation_model_id.as_deref(), Some(id.as_str()));
            assert!(capability.edit_model_id.is_none());
            assert_eq!(capability.max_references, 0);
            assert_eq!(capability.sizes.len(), 8);
            assert_eq!(capability.profile.unwrap().model, "z-image-turbo");
        }
    }
}

#[test]
fn auto_model_supports_new_catalog_and_legacy_edit_names_without_rebinding() {
    for (id, edit) in [
        ("a2e", "a2e-i2i"),
        ("a2e-i2i", "a2e-i2i"),
        ("a2e:i2i", "a2e:i2i"),
        ("i2i", "i2i"),
    ] {
        let capability = official_image_capability(id).unwrap();
        assert_eq!(capability.generation_model_id.as_deref(), Some("a2e"));
        assert_eq!(capability.edit_model_id.as_deref(), Some(edit));
        assert_eq!(capability.sizes.len(), 8);
    }
    let mut old = official_image_capability("a2e").unwrap();
    old.profile.as_mut().unwrap().revision = 1;
    old.resolution = None;
    old.edit_model_id = Some("a2e:i2i".into());
    let config = json!({"imageCapability":old,"editModelId":"a2e:i2i"});
    let saved = normalize_image_model_config("custom_image", "a2e", &config.to_string())
        .unwrap()
        .unwrap();
    let parsed: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(parsed["imageCapability"]["profile"]["revision"], 3);
    assert_eq!(parsed["imageCapability"]["editModelId"], "a2e:i2i");
    assert_eq!(parsed["editModelId"], "a2e:i2i");
    assert!(
        normalize_image_model_config("custom_image", "a2e", &saved)
            .unwrap()
            .is_none()
    );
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
