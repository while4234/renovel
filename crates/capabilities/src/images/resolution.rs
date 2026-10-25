use super::{ImageCapability, QWEN_1K, QWEN_2K, image_sizes};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageResolutionParameter {
    Resolution,
    ImageSize,
    Size,
}

impl ImageResolutionParameter {
    pub fn wire_name(&self) -> Option<&'static str> {
        match self {
            Self::Resolution => Some("resolution"),
            Self::ImageSize => Some("image_size"),
            Self::Size => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageResolutionOption {
    pub value: String,
    /// When present, this tier uses only these native size presets (e.g. Qwen).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sizes: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageResolutionCapability {
    pub parameter: ImageResolutionParameter,
    pub options: Vec<ImageResolutionOption>,
}

pub fn resolution_rank(value: &str) -> Option<u32> {
    match value {
        "1K" => Some(1024),
        "1080P" => Some(1080),
        "2K" => Some(2048),
        "3K" => Some(3072),
        "4K" => Some(4096),
        _ => None,
    }
}

pub(super) fn official_resolution(model: &str) -> Option<ImageResolutionCapability> {
    use ImageResolutionParameter::{ImageSize, Resolution, Size};
    let (parameter, values): (_, &[&str]) = match model {
        "a2e" | "z-image-turbo" | "zimage" | "zimage-turbo" | "z-image" => {
            (Resolution, &["1K", "1080P", "2K"])
        }
        // Lower aliases are promoted by A2E; expose the distinct effective tiers.
        "seedream-4.5" => (Resolution, &["2K", "4K"]),
        "seedream-5.0" => (Resolution, &["2K", "3K"]),
        "seedream-5.0-pro" | "kling-image-3.0" | "flux-2-pro" => (Resolution, &["1K", "2K"]),
        "nano-banana-pro" | "nano-banana-2" | "nano-banana-2-1" => (ImageSize, &["1K", "2K", "4K"]),
        "qwen-image-3.0-pro" => (Size, &["1K", "2K"]),
        _ => return None,
    };
    Some(ImageResolutionCapability {
        parameter,
        options: values
            .iter()
            .map(|value| ImageResolutionOption {
                value: (*value).into(),
                sizes: (model == "qwen-image-3.0-pro").then(|| {
                    image_sizes(if *value == "1K" { QWEN_1K } else { QWEN_2K })
                        .into_iter()
                        .map(|s| s.size)
                        .collect()
                }),
            })
            .collect(),
    })
}

impl ImageCapability {
    pub fn valid_resolution_capability(&self) -> bool {
        self.resolution.as_ref().is_none_or(|resolution| {
            !resolution.options.is_empty()
                && resolution.options.len() <= 5
                && resolution
                    .options
                    .iter()
                    .enumerate()
                    .all(|(index, option)| {
                        resolution_rank(&option.value).is_some()
                            && !resolution.options[..index]
                                .iter()
                                .any(|old| old.value == option.value)
                            && option.sizes.as_ref().is_none_or(|sizes| {
                                !sizes.is_empty()
                                    && sizes.iter().all(|size| {
                                        self.sizes.iter().any(|preset| &preset.size == size)
                                    })
                            })
                    })
        })
    }

    /// Defaults to the lowest supported tier, never the provider's default.
    /// Legacy requests with explicit native pixels keep that size's lowest tier.
    pub fn selected_resolution(
        &self,
        size: Option<&str>,
        requested: Option<&str>,
    ) -> Result<Option<&ImageResolutionOption>, String> {
        let Some(resolution) = &self.resolution else {
            return if requested.is_some() {
                Err("该模型不支持选择分辨率".into())
            } else {
                Ok(None)
            };
        };
        if !self.valid_resolution_capability() {
            return Err("模型分辨率配置无效".into());
        }
        let option = resolution
            .options
            .iter()
            .filter(|option| requested.is_none_or(|value| value == option.value))
            .filter(|option| {
                option
                    .sizes
                    .as_ref()
                    .is_none_or(|sizes| size.is_none_or(|size| sizes.iter().any(|s| s == size)))
            })
            .min_by_key(|option| resolution_rank(&option.value));
        option
            .map(Some)
            .ok_or_else(|| "该模型不支持所选分辨率和比例，请重新选择".into())
    }
}
