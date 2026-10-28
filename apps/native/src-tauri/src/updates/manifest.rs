use super::sources::Source;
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
    pub source: Source,
    pub target: String,
}

impl Candidate {
    pub fn from_source(&self, source: Source) -> Result<Self, String> {
        let mut candidate = self.clone();
        candidate.url = artifact_url(&self.raw, &self.target, &self.info.version, source)?;
        candidate.source = source;
        Ok(candidate)
    }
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

pub fn trusted_download(url: &Url, version: &str, source: Source) -> bool {
    #[cfg(feature = "update-test-source")]
    if super::sources::test_url(url) {
        return true;
    }
    url.scheme() == "https"
        && url.host_str() == Some(source.host())
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.path().starts_with(&format!(
            "/{}/releases/download/v{version}/",
            source.repository()
        ))
        && url.path_segments().is_some_and(|parts| parts.count() == 6)
        && url
            .path_segments()
            .and_then(|mut p| p.next_back())
            .is_some_and(|file| {
                !file.is_empty()
                    && file
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            })
}

fn artifact<'a>(raw: &'a Value, target: &str) -> Result<&'a Value, String> {
    match target {
        "windows-x86_64" => raw
            .get("platforms")
            .and_then(|p| p.get(target))
            .ok_or_else(|| "更新不支持此电脑架构".into()),
        "android-aarch64" => Ok(raw),
        _ => Err("此平台暂不支持应用内更新".into()),
    }
}

fn artifact_url(raw: &Value, target: &str, version: &str, source: Source) -> Result<Url, String> {
    let artifact = artifact(raw, target)?;
    let value = if source == Source::Github {
        string(artifact, "url")?
    } else {
        artifact
            .get("mirrors")
            .and_then(|m| m.get(source.id()))
            .and_then(Value::as_str)
            .ok_or("此版本尚未提供国内源附件")?
    };
    let url = Url::parse(value).map_err(|_| "更新下载地址无效")?;
    if !trusted_download(&url, version, source) {
        return Err("更新下载地址不是官方版本附件".into());
    }
    Ok(url)
}

pub fn parse(
    raw: Value,
    target: &str,
    current: &str,
    source: Source,
) -> Result<Option<Candidate>, String> {
    let announced = string(&raw, "version")?.trim_start_matches('v');
    let version = Version::parse(announced).map_err(|_| "更新版本号无效")?;
    let current = Version::parse(current).map_err(|_| "当前版本号无效")?;
    if !version.pre.is_empty() || !version.build.is_empty() {
        return Err("正式更新入口不能包含测试版本".into());
    }
    let artifact = artifact(&raw, target)?;
    artifact_url(&raw, target, announced, Source::Github)?;
    let url = artifact_url(&raw, target, announced, source)?;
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
    Ok(Some(Candidate {
        info,
        url,
        raw,
        source,
        target: target.into(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_mirrors_preserves_the_verified_release_identity() {
        let mut raw = release("0.2.0");
        raw["mirrors"] = serde_json::json!({"gitee":format!("https://gitee.com/{}/releases/download/v0.2.0/renovel.apk", super::super::sources::GITEE_REPOSITORY)});
        let original = parse(raw.clone(), "android-aarch64", "0.1.0", Source::Gitee)
            .unwrap()
            .unwrap();
        let fallback = original.from_source(Source::Github).unwrap();
        assert_eq!(original.info.sha256, fallback.info.sha256);
        assert_eq!(original.info.size, fallback.info.size);
        assert_eq!(original.info.version, fallback.info.version);
        assert_eq!(original.raw, fallback.raw);
        assert_eq!(fallback.url.host_str(), Some("github.com"));
        for url in [
            "https://evil.example/update.apk",
            "https://gitee.com/other/repo/releases/download/v0.2.0/a.apk",
            "https://gitee.com/RondleLiu/renovel-releases/releases/download/v0.1.0/a.apk",
        ] {
            raw["mirrors"]["gitee"] = Value::from(url);
            assert!(parse(raw.clone(), "android-aarch64", "0.1.0", Source::Gitee).is_err());
        }
        assert!(parse(release("0.2.0"), "android-aarch64", "0.1.0", Source::Gitee).is_err());
    }
    fn release(version: &str) -> Value {
        serde_json::json!({"version":version,"appId":"com.while4234.renovel","versionCode":2000,
            "url":format!("https://github.com/{REPOSITORY}/releases/download/v{version}/renovel.apk"),
            "size":42,"sha256":"a".repeat(64)})
    }
    #[test]
    fn upgrades_only_and_numeric_versions() {
        assert!(
            parse(release("0.2.0"), "android-aarch64", "0.1.0", Source::Github)
                .unwrap()
                .is_some()
        );
        assert!(
            parse(release("0.2.0"), "android-aarch64", "0.2.0", Source::Github)
                .unwrap()
                .is_none()
        );
        assert!(
            parse(
                release("0.2.0"),
                "android-aarch64",
                "0.10.0",
                Source::Github
            )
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
            assert!(
                parse(raw, "android-aarch64", "0.1.0", Source::Github).is_err(),
                "{field}"
            );
        }
    }
    #[test]
    fn platform_and_manifest_validation_precede_version_comparison() {
        assert!(parse(release("0.2.0"), "windows-x86_64", "0.1.0", Source::Github).is_err());
        assert!(
            parse(
                release("0.2.0-beta.1"),
                "android-aarch64",
                "0.1.0",
                Source::Github
            )
            .is_err()
        );
        let mut raw = release("0.2.0");
        raw["sha256"] = Value::Null;
        assert!(parse(raw, "android-aarch64", "0.3.0", Source::Github).is_err());
    }
}
