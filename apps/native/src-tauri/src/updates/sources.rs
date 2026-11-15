use super::manifest;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, io::Write, path::Path, time::Duration};
use url::Url;

pub const GITEE_REPOSITORY: &str = "RondleLiu/renovel-releases";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourcePreference {
    #[default]
    Auto,
    Gitee,
    Github,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Gitee,
    Github,
}

impl SourcePreference {
    pub fn sources(self) -> &'static [Source] {
        match self {
            Self::Auto => &[Source::Gitee, Source::Github],
            Self::Gitee => &[Source::Gitee],
            Self::Github => &[Source::Github],
        }
    }
    pub fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }
    pub fn save(self, path: &Path) -> Result<(), String> {
        let pending = path.with_extension("tmp");
        let mut file = fs::File::create(&pending).map_err(|_| "无法保存更新源设置")?;
        file.write_all(&serde_json::to_vec(&self).map_err(|_| "更新源设置无效")?)
            .and_then(|_| file.sync_all())
            .map_err(|_| "无法保存更新源设置")?;
        drop(file);
        fs::rename(pending, path).map_err(|_| "无法保存更新源设置".into())
    }
}

impl Source {
    pub fn id(self) -> &'static str {
        match self {
            Self::Gitee => "gitee",
            Self::Github => "github",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Gitee => "Gitee 国内源",
            Self::Github => "GitHub",
        }
    }
    pub fn other(self) -> Self {
        match self {
            Self::Gitee => Self::Github,
            Self::Github => Self::Gitee,
        }
    }
    pub fn repository(self) -> &'static str {
        match self {
            Self::Gitee => GITEE_REPOSITORY,
            Self::Github => manifest::REPOSITORY,
        }
    }
    pub fn host(self) -> &'static str {
        match self {
            Self::Gitee => "gitee.com",
            Self::Github => "github.com",
        }
    }
    pub fn endpoint(self, platform: &str) -> String {
        #[cfg(feature = "update-test-source")]
        if let Some(base) = option_env!("RENOVEL_UPDATE_TEST_BASE") {
            return format!(
                "{}/{}/{}",
                base.trim_end_matches('/'),
                self.id(),
                if self == Self::Gitee {
                    "release.json"
                } else {
                    manifest_file(platform)
                }
            );
        }
        match self {
            Self::Gitee => {
                // Gitee can return the newest stable release on a later page
                // even when it was created most recently.  The old 20-item
                // window left v1.0.17 on page two, so an installed client
                // incorrectly reported that v1.0.16 was current.  Read the
                // first API page with the largest supported window and still
                // select the numerically highest stable semver below.
                format!(
                    "https://gitee.com/api/v5/repos/{GITEE_REPOSITORY}/releases?page=1&per_page=100"
                )
            }
            Self::Github => format!(
                "https://github.com/{}/releases/latest/download/{}",
                self.repository(),
                manifest_file(platform)
            ),
        }
    }
    pub fn trusts_redirect(self, url: &Url) -> bool {
        #[cfg(feature = "update-test-source")]
        if test_url(url) {
            return true;
        }
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
            && match self {
                Self::Gitee => matches!(url.host_str(), Some("gitee.com" | "foruda.gitee.com")),
                Self::Github => matches!(
                    url.host_str(),
                    Some(
                        "github.com"
                            | "release-assets.githubusercontent.com"
                            | "objects.githubusercontent.com"
                    )
                ),
            }
    }
}

#[cfg(feature = "update-test-source")]
pub fn test_url(url: &Url) -> bool {
    option_env!("RENOVEL_UPDATE_TEST_BASE")
        .and_then(|base| Url::parse(base).ok())
        .is_some_and(|base| url.origin() == base.origin() && url.path().starts_with(base.path()))
}

pub fn manifest_file(platform: &str) -> &'static str {
    if platform == "android-aarch64" {
        "android-latest.json"
    } else {
        "latest.json"
    }
}

pub fn client(source: Source) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("RENovel-Updater")
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() > 5 {
                return attempt.error("too many redirects");
            }
            if source.trusts_redirect(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("untrusted update redirect")
            }
        }))
        .build()
        .map_err(|_| "无法初始化更新连接".into())
}

async fn fetch_json(source: Source, url: &str) -> Result<Value, String> {
    let mut response = client(source)?
        .get(url)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|_| "无法连接更新服务，请检查网络或切换更新源")?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err("暂未发布可用的更新信息".into());
    }
    if !response.status().is_success() {
        return Err(format!(
            "更新服务暂不可用（HTTP {}）",
            response.status().as_u16()
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "更新信息下载中断")? {
        if bytes.len() + chunk.len() > 256 * 1024 {
            return Err("更新信息超过大小限制".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| "更新信息格式不正确，请稍后重试".into())
}

pub fn gitee_manifest_url(release: &Value, platform: &str) -> Result<(String, Url), String> {
    if release.get("prerelease").and_then(Value::as_bool) != Some(false) {
        return Err("国内源尚未发布稳定版本".into());
    }
    let tag = release
        .get("tag_name")
        .and_then(Value::as_str)
        .ok_or("国内源版本标签缺失")?;
    let version = tag.strip_prefix('v').ok_or("国内源版本标签无效")?;
    let parsed = semver::Version::parse(version).map_err(|_| "国内源版本标签无效")?;
    if !parsed.pre.is_empty() || !parsed.build.is_empty() || parsed.to_string() != version {
        return Err("国内源版本标签无效".into());
    }
    let file = manifest_file(platform);
    let assets = release
        .get("assets")
        .and_then(Value::as_array)
        .ok_or("国内源缺少更新附件")?;
    let matches: Vec<_> = assets
        .iter()
        .filter(|asset| asset.get("name").and_then(Value::as_str) == Some(file))
        .collect();
    if matches.len() != 1 {
        return Err("国内源更新附件尚未就绪".into());
    }
    let url = Url::parse(
        matches[0]
            .get("browser_download_url")
            .and_then(Value::as_str)
            .ok_or("国内源附件地址缺失")?,
    )
    .map_err(|_| "国内源附件地址无效")?;
    if !manifest::trusted_download(&url, version, Source::Gitee)
        || url.path_segments().and_then(|mut p| p.next_back()) != Some(file)
    {
        return Err("国内源更新附件不是官方版本文件".into());
    }
    Ok((version.into(), url))
}

fn latest_stable(releases: &Value) -> Result<&Value, String> {
    releases
        .as_array()
        .ok_or("国内源版本列表格式无效")?
        .iter()
        .filter_map(|release| {
            if release.get("prerelease").and_then(Value::as_bool) != Some(false) {
                return None;
            }
            let version =
                semver::Version::parse(release.get("tag_name")?.as_str()?.strip_prefix('v')?)
                    .ok()?;
            if !version.pre.is_empty() || !version.build.is_empty() {
                return None;
            }
            Some((version, release))
        })
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(_, release)| release)
        .ok_or_else(|| "国内源尚未发布稳定版本".into())
}

pub async fn fetch_manifest(source: Source, platform: &str) -> Result<Value, String> {
    let response = fetch_json(source, &source.endpoint(platform)).await?;
    if source == Source::Github {
        return Ok(response);
    }
    let (version, url) = gitee_manifest_url(latest_stable(&response)?, platform)?;
    let manifest = fetch_json(source, url.as_str()).await?;
    if manifest.get("version").and_then(Value::as_str) != Some(version.as_str()) {
        return Err("国内源版本信息与附件不一致".into());
    }
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_uploads_never_hide_the_current_stable_release() {
        let releases = serde_json::json!([
            {"tag_name":"v0.10.0","prerelease":true},
            {"tag_name":"v0.2.0","prerelease":false},
            {"tag_name":"v0.1.9","prerelease":false},
            {"tag_name":"v1.0.0-beta.1","prerelease":false}
        ]);
        assert_eq!(latest_stable(&releases).unwrap()["tag_name"], "v0.2.0");
        assert!(latest_stable(&serde_json::json!([])).is_err());
        assert!(latest_stable(&serde_json::json!({})).is_err());
    }
    #[test]
    fn preference_is_restricted_persisted_and_defaults_to_domestic_first() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("source.json");
        assert_eq!(SourcePreference::load(&file), SourcePreference::Auto);
        assert_eq!(
            SourcePreference::Auto.sources(),
            &[Source::Gitee, Source::Github]
        );
        for choice in [
            SourcePreference::Gitee,
            SourcePreference::Github,
            SourcePreference::Auto,
        ] {
            choice.save(&file).unwrap();
            assert_eq!(SourcePreference::load(&file), choice);
        }
        assert!(serde_json::from_str::<SourcePreference>("\"https://evil.example\"").is_err());
        fs::write(&file, "broken").unwrap();
        assert_eq!(SourcePreference::load(&file), SourcePreference::Auto);
    }
    #[test]
    fn redirects_are_https_and_source_specific() {
        assert!(Source::Gitee.trusts_redirect(
            &Url::parse("https://foruda.gitee.com/assets/file?signature=example").unwrap()
        ));
        for url in [
            "http://foruda.gitee.com/a",
            "https://gitee.com.evil.example/a",
            "https://user@gitee.com/a",
            "https://github.com/a",
        ] {
            assert!(!Source::Gitee.trusts_redirect(&Url::parse(url).unwrap()));
        }
        assert!(
            !Source::Github.trusts_redirect(&Url::parse("https://foruda.gitee.com/a").unwrap())
        );
    }
    #[test]
    fn gitee_discovery_rejects_previews_wrong_versions_and_foreign_assets() {
        let release = serde_json::json!({"tag_name":"v0.2.0","prerelease":false,"assets":[{
            "name":"latest.json", "browser_download_url":format!("https://gitee.com/{GITEE_REPOSITORY}/releases/download/v0.2.0/latest.json")}]});
        assert!(gitee_manifest_url(&release, "windows-x86_64").is_ok());
        assert!(gitee_manifest_url(&release, "android-aarch64").is_err());
        for (field, value) in [
            ("prerelease", Value::Bool(true)),
            ("tag_name", Value::from("v0.2.0-beta.1")),
            ("tag_name", Value::from("v0.2.1")),
            ("assets", serde_json::json!([])),
        ] {
            let mut invalid = release.clone();
            invalid[field] = value;
            assert!(gitee_manifest_url(&invalid, "windows-x86_64").is_err());
        }
        let mut invalid = release;
        invalid["assets"][0]["browser_download_url"] =
            Value::from("https://gitee.com/other/repo/releases/download/v0.2.0/latest.json");
        assert!(gitee_manifest_url(&invalid, "windows-x86_64").is_err());
    }

    #[test]
    fn gitee_discovery_requests_a_large_first_page() {
        let endpoint = Source::Gitee.endpoint("windows-x86_64");
        assert!(endpoint.contains("page=1"));
        assert!(endpoint.contains("per_page=100"));
    }
}
