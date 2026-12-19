//! Whether a newer version has been published. Asks GitHub for the latest release of the app's repository; nothing
//! about the user or this PC is sent.

use serde::Serialize;
use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::transcription::http::client;

pub const OFFICIAL: &str = "https://api.github.com";
const REPOSITORY: &str = "kosandra0/Voiscription";

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub version: String,
    /// The release page, on the app's own repository.
    pub url: String,
}

/// "v1.10.0" and "1.10.0" as numbers. Anything else is not a version this app publishes.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u32>().ok());
    let v = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(v)
}

pub fn newer(candidate: &str, current: &str) -> bool {
    matches!((numbers(candidate), numbers(current)), (Some(a), Some(b)) if a > b)
}

/// Where the Android app is published: the website only, never the GitHub releases (those are the Windows app).
pub const ANDROID_SITE: &str = "https://kosandra0.github.io/Voiscription/";

/// The newest Android version, from `android/latest.json` on the website, if it is newer than `current`.
/// The file is `{"version": "1.1.0", "url": "https://kosandra0.github.io/Voiscription/#android"}`; a link anywhere
/// else is not followed. The direct-typing APK (`direct`) has an entry of its own in the same file, so it is updated to
/// its own kind: `{"direct": {"version": "1.6.0", "url": "…#direct"}}`.
pub async fn latest_android(site: &str, current: &str, direct: bool) -> AppResult<Option<Release>> {
    let failed = || AppError::Cloud("Could not check for a new version.".into());
    let response = client()
        .get(format!("{site}android/latest.json"))
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .map_err(|_| failed())?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(failed());
    }
    let v: Value = serde_json::from_str(&response.text().await.map_err(|_| failed())?).map_err(|_| failed())?;
    let v = if direct { &v["direct"] } else { &v };
    let version = v["version"].as_str().unwrap_or("");
    if !newer(version, current) {
        return Ok(None);
    }
    let url = v["url"].as_str().filter(|u| u.starts_with(ANDROID_SITE)).map(str::to_string);
    Ok(Some(Release {
        version: version.trim_start_matches('v').to_string(),
        url: url.unwrap_or(format!("{ANDROID_SITE}{}", if direct { "#direct" } else { "#standard" })),
    }))
}

/// The latest release, if it is newer than `current`.
pub async fn latest(base: &str, current: &str) -> AppResult<Option<Release>> {
    let failed = || AppError::Cloud("Could not check for a new version.".into());
    let response = client()
        .get(format!("{base}/repos/{REPOSITORY}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .map_err(|_| failed())?;
    if !response.status().is_success() {
        return Err(failed());
    }
    let v: Value = serde_json::from_str(&response.text().await.map_err(|_| failed())?).map_err(|_| failed())?;
    let tag = v["tag_name"].as_str().unwrap_or("");
    if v["draft"] == true || v["prerelease"] == true || !newer(tag, current) {
        return Ok(None);
    }
    let page = format!("https://github.com/{REPOSITORY}/releases/");
    let url = v["html_url"].as_str().filter(|u| u.starts_with(&page)).map(str::to_string);
    Ok(Some(Release { version: tag.trim_start_matches('v').to_string(), url: url.unwrap_or(format!("{page}latest")) }))
}

#[cfg(test)]
mod tests {
    use super::super::fake;
    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(newer("v1.10.0", "1.9.9"));
        assert!(newer("2.0.0", "1.8.0"));
        for not in ["1.8.0", "v1.7.9", "1.8", "latest", "1.8.0.1", "v1.9.0-beta"] {
            assert!(!newer(not, "1.8.0"), "{not}");
        }
    }

    #[tokio::test]
    async fn each_android_version_is_updated_to_its_own_kind() {
        let (api, _) = fake::serve(|_| {
            let body = r#"{"version":"1.7.0","url":"https://elsewhere.example/x","direct":{"version":"1.6.0"}}"#;
            (200, body.into())
        });
        let site = format!("{}/", api.base);
        let standard = latest_android(&site, "1.6.0", false).await.unwrap().unwrap();
        assert_eq!((standard.version.as_str(), standard.url.ends_with("#standard")), ("1.7.0", true));
        assert_eq!(latest_android(&site, "1.6.0", true).await.unwrap(), None);
        let direct = latest_android(&site, "1.5.0", true).await.unwrap().unwrap();
        assert_eq!((direct.version.as_str(), direct.url.ends_with("#direct")), ("1.6.0", true));
        // A website without the second APK says nothing new.
        let (api, _) = fake::serve(|_| (200, r#"{"version":"1.7.0"}"#.into()));
        assert_eq!(latest_android(&format!("{}/", api.base), "1.6.0", true).await.unwrap(), None);
    }

    #[tokio::test]
    async fn only_a_newer_published_release_counts() {
        let (api, log) = fake::serve(|_| {
            let body =
                r#"{"tag_name":"v9.0.0","html_url":"https://elsewhere.example/x","draft":false,"prerelease":false}"#;
            (200, body.into())
        });
        let found = latest(&api.base, "1.8.0").await.unwrap().unwrap();
        assert_eq!(found.version, "9.0.0");
        assert_eq!(found.url, "https://github.com/kosandra0/Voiscription/releases/latest", "no other site is opened");
        assert_eq!(log.lock().unwrap()[0].path, "/repos/kosandra0/Voiscription/releases/latest");
        assert_eq!(latest(&api.base, "9.0.0").await.unwrap(), None);
    }
}
