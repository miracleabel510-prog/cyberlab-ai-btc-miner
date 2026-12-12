//! Notify-only update check.
//!
//! The app asks GitHub for the newest published release of its own
//! repository and, if it is newer, says so and offers to open the release
//! page in the browser. It never downloads or runs anything: the user
//! downloads the signed installer, checks it against the published
//! SHA256SUMS and installs it themselves. This keeps the plan's rule of
//! "no arbitrary executable downloads" for the app itself too.

use crate::market_http::HttpFetcher;
use market_data::Fetcher;
use serde::Serialize;
use serde_json::Value;

pub const LATEST_URL: &str = "https://api.github.com/repos/miracleabel510-prog/cyberlab-ai-btc-miner/releases/latest";
/// Only pages under this prefix may be opened.
pub const RELEASES_PREFIX: &str = "https://github.com/miracleabel510-prog/cyberlab-ai-btc-miner/releases/";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UpdateInfo {
    pub current: String,
    pub latest: Option<String>,
    pub newer: bool,
    pub url: Option<String>,
    pub published_at: Option<String>,
    pub checked_at: u64,
    /// Set when the check itself failed.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub tag: String,
    pub url: String,
    pub published_at: Option<String>,
}

/// `v1.2.3`, `1.2.3` or `1.2.3-beta.1` (pre-release suffix ignored).
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let core = s.trim().trim_start_matches(['v', 'V']);
    let core = core.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let v = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next().unwrap_or("0").parse().ok()?,
    );
    if parts.next().is_some() {
        return None;
    }
    Some(v)
}

pub fn is_newer(current: &str, latest: &str) -> bool {
    match (parse_version(current), parse_version(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

/// Parse GitHub's `releases/latest` reply. Drafts and pre-releases are
/// ignored, and the page link must point at this repository's releases.
pub fn parse_latest(body: &str) -> Result<Release, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("unreadable reply from GitHub: {e}"))?;
    if v.get("draft").and_then(Value::as_bool) == Some(true)
        || v.get("prerelease").and_then(Value::as_bool) == Some(true)
    {
        return Err("the newest release is not final yet".into());
    }
    let tag = v
        .get("tag_name")
        .and_then(Value::as_str)
        .filter(|t| parse_version(t).is_some())
        .ok_or("GitHub's reply has no version tag")?;
    let url = v
        .get("html_url")
        .and_then(Value::as_str)
        .filter(|u| u.starts_with(RELEASES_PREFIX))
        .ok_or("GitHub's reply has no release page for this app")?;
    Ok(Release {
        tag: tag.to_string(),
        url: url.to_string(),
        published_at: v.get("published_at").and_then(Value::as_str).map(String::from),
    })
}

pub fn check_with(fetcher: &impl Fetcher, current: &str, now: u64) -> UpdateInfo {
    let mut info = UpdateInfo {
        current: current.to_string(),
        latest: None,
        newer: false,
        url: None,
        published_at: None,
        checked_at: now,
        error: None,
    };
    match fetcher.get(LATEST_URL).and_then(|body| parse_latest(&body)) {
        Ok(r) => {
            info.newer = is_newer(current, &r.tag);
            info.latest = Some(r.tag);
            info.url = Some(r.url);
            info.published_at = r.published_at;
        }
        Err(e) if e.contains("404") => info.error = Some("no release has been published yet".into()),
        Err(e) => info.error = Some(e),
    }
    info
}

pub fn check(now: u64) -> UpdateInfo {
    check_with(&HttpFetcher::new(), env!("CARGO_PKG_VERSION"), now)
}

/// Open a release page in the default browser. Only this repository's
/// release pages are accepted.
pub fn open_release_page(url: &str) -> Result<(), String> {
    let ok = url.starts_with(RELEASES_PREFIX)
        && url.len() < 300
        && url
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/:.-_".contains(c));
    if !ok {
        return Err("only this app's release pages can be opened".into());
    }
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("could not open the browser: {e}"))
    }
    #[cfg(not(windows))]
    {
        Err(format!("open {url} in your browser"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_version("1.10"), Some((1, 10, 0)));
        assert_eq!(parse_version("1.2.3-beta.1"), Some((1, 2, 3)));
        assert_eq!(parse_version("latest"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
        assert!(is_newer("0.1.0", "v0.2.0"));
        assert!(is_newer("0.2.0", "v0.10.0"));
        assert!(!is_newer("0.2.0", "v0.2.0"));
        assert!(!is_newer("0.3.0", "v0.2.9"));
        assert!(!is_newer("0.2.0", "garbage"));
    }

    const LATEST: &str = r#"{"tag_name":"v0.3.0","name":"CyberLab AI Miner 0.3.0","draft":false,"prerelease":false,
        "html_url":"https://github.com/miracleabel510-prog/cyberlab-ai-btc-miner/releases/tag/v0.3.0",
        "published_at":"2027-01-10T12:00:00Z","assets":[]}"#;

    #[test]
    fn parses_github_reply() {
        let r = parse_latest(LATEST).unwrap();
        assert_eq!(r.tag, "v0.3.0");
        assert!(r.url.ends_with("/releases/tag/v0.3.0"));
        assert!(parse_latest(&LATEST.replace("\"draft\":false", "\"draft\":true")).is_err());
        assert!(parse_latest(&LATEST.replace("miracleabel510-prog/cyberlab-ai-btc-miner", "someone/else")).is_err());
        assert!(parse_latest("{}").is_err());
    }

    #[test]
    fn check_reports_newer_and_errors() {
        let ok = |_: &str| -> Result<String, String> { Ok(LATEST.to_string()) };
        let info = check_with(&ok, "0.2.0", 5);
        assert!(info.newer);
        assert_eq!(info.latest.as_deref(), Some("v0.3.0"));
        let same = check_with(&ok, "0.3.0", 5);
        assert!(!same.newer);
        let missing = |_: &str| -> Result<String, String> { Err("HTTP 404 from api.github.com".into()) };
        assert_eq!(check_with(&missing, "0.2.0", 5).error.as_deref(), Some("no release has been published yet"));
    }

    #[test]
    fn only_release_pages_open() {
        assert!(open_release_page("https://evil.example/releases/").is_err());
        assert!(open_release_page("https://github.com/miracleabel510-prog/cyberlab-ai-btc-miner/releases/tag/v1.0.0?x=\"").is_err());
        assert!(open_release_page("file:///C:/Windows/System32/calc.exe").is_err());
    }
}
