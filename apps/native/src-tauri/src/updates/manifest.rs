use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

pub const REPOSITORY: &str = "while4234/renovel-releases";
pub const MAX_PACKAGE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    pub version: String,
    pub notes: String,
    pub published_at: String,
    pub size: u64,
    pub sha256: String,
    pub version_code: Option<u64>,
}

#[derive(Clone)]
pub struct Candidate {
    pub info: ReleaseInfo,
    pub url: Url,
    pub raw: Value,
}

pub fn platform() -> &'static str {
    if cfg!(all(windows, target_arch = "x86_64")) {
        "windows-x86_64"
    } else if cfg!(all(target_os = "android", target_arch = "aarch64")) {
        "android-aarch64"
    } else {
        "unsupported"
    }
}

pub fn endpoint(platform: &str) -> String {
    let file = if platform == "android-aarch64" {
        "android-latest.json"
    } else {
        "latest.json"
    };
    #[cfg(feature = "update-test-source")]
    if let Some(base) = option_env!("RENOVEL_UPDATE_TEST_BASE") {
        return format!("{}/{file}", base.trim_end_matches('/'));
    }
    format!("https://github.com/{REPOSITORY}/releases/latest/download/{file}")
}

fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("更新信息缺少 {key}"))
}

pub fn version_code(version: &Version) -> Result<u64, String> {
    if version.major > 2000 || version.minor > 999 || version.patch > 999 {
        return Err("版本号超出 Android 支持范围".into());
    }
    Ok(version.major * 1_000_000 + version.minor * 1_000 + version.patch)
}

pub fn trusted_download(url: &Url, version: &str) -> bool {
    #[cfg(feature = "update-test-source")]
    if let Some(base) = option_env!("RENOVEL_UPDATE_TEST_BASE") {
        if let Ok(base) = Url::parse(base) {
            if url.origin() == base.origin() && url.path().starts_with(base.path()) {
                return true;
            }
        }
    }
    url.scheme() == "https"
        && url.host_str() == Some("github.com")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url
            .path()
            .starts_with(&format!("/{REPOSITORY}/releases/download/v{version}/"))
        && url.path_segments().is_some_and(|parts| parts.count() == 6)
}

pub fn parse(raw: Value, target: &str, current: &str) -> Result<Option<Candidate>, String> {
    let announced = string(&raw, "version")?.trim_start_matches('v');
    let version = Version::parse(announced).map_err(|_| "更新版本号无效")?;
    let current = Version::parse(current).map_err(|_| "当前版本号无效")?;
    if !version.pre.is_empty() || !version.build.is_empty() {
        return Err("正式更新入口不能包含测试版本".into());
    }
    let artifact = match target {
        "windows-x86_64" => raw
            .get("platforms")
            .and_then(|p| p.get(target))
            .ok_or("更新不支持此电脑架构")?,
        "android-aarch64" => &raw,
        _ => return Err("此平台暂不支持应用内更新".into()),
    };
    let url = Url::parse(string(artifact, "url")?).map_err(|_| "更新下载地址无效")?;
    if !trusted_download(&url, announced) {
        return Err("更新下载地址不是官方版本附件".into());
    }
    let size = artifact
        .get("size")
        .and_then(Value::as_u64)
        .filter(|s| *s > 0 && *s <= MAX_PACKAGE_BYTES)
        .ok_or("更新包大小无效")?;
    let sha256 = string(artifact, "sha256")?.to_lowercase();
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("更新包校验值无效".into());
    }
    let code = if target == "android-aarch64" {
        if string(&raw, "appId")? != "com.while4234.renovel" {
            return Err("更新包应用标识不匹配".into());
        }
        let code = raw
            .get("versionCode")
            .and_then(Value::as_u64)
            .ok_or("缺少 Android 版本代码")?;
        if code != version_code(&version)? {
            return Err("Android 版本代码与版本不匹配".into());
        }
        Some(code)
    } else {
        if string(artifact, "signature")?.len() > 4096 {
            return Err("更新签名无效".into());
        }
        None
    };
    if version <= current {
        return Ok(None);
    }
    let info = ReleaseInfo {
        version: version.to_string(),
        notes: raw
            .get("notes")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(16_000)
            .collect(),
        published_at: raw
            .get("pub_date")
            .and_then(Value::as_str)
            .unwrap_or("")
            .into(),
        size,
        sha256,
        version_code: code,
    };
    Ok(Some(Candidate { info, url, raw }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn release(version: &str) -> Value {
        serde_json::json!({"version":version,"appId":"com.while4234.renovel","versionCode":2000,
            "url":format!("https://github.com/{REPOSITORY}/releases/download/v{version}/renovel.apk"),
            "size":42,"sha256":"a".repeat(64)})
    }
    #[test]
    fn upgrades_only_and_numeric_versions() {
        assert!(
            parse(release("0.2.0"), "android-aarch64", "0.1.0")
                .unwrap()
                .is_some()
        );
        assert!(
            parse(release("0.2.0"), "android-aarch64", "0.2.0")
                .unwrap()
                .is_none()
        );
        assert!(
            parse(release("0.2.0"), "android-aarch64", "0.10.0")
                .unwrap()
                .is_none()
        );
    }
    #[test]
    fn rejects_wrong_identity_or_untrusted_location() {
        for (field, value) in [
            ("appId", serde_json::json!("other.app")),
            ("versionCode", serde_json::json!(1001)),
            ("url", serde_json::json!("https://evil.example/update.apk")),
            ("sha256", serde_json::json!("bad")),
            ("size", serde_json::json!(MAX_PACKAGE_BYTES + 1)),
        ] {
            let mut raw = release("0.2.0");
            raw[field] = value;
            assert!(parse(raw, "android-aarch64", "0.1.0").is_err(), "{field}");
        }
    }
    #[test]
    fn platform_and_manifest_validation_precede_version_comparison() {
        assert!(parse(release("0.2.0"), "windows-x86_64", "0.1.0").is_err());
        assert!(parse(release("0.2.0-beta.1"), "android-aarch64", "0.1.0").is_err());
        let mut raw = release("0.2.0");
        raw["sha256"] = Value::Null;
        assert!(parse(raw, "android-aarch64", "0.3.0").is_err());
    }
}
