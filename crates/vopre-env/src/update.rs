//! Lightweight, non-blocking check against GitHub Releases for newer versions of Vopre.

use std::time::Duration;

use serde::Deserialize;

const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/resin0000/Vopre/releases/latest";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// A published release newer than the running app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseUpdate {
    /// Cleaned version string (without a leading `v`), e.g. `"0.2.0"`.
    pub version: String,
    /// Browser URL of the release page.
    pub url: String,
}

#[derive(Deserialize)]
struct LatestRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` when `candidate` is strictly newer than `current` (semver major.minor.patch).
pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    match (parse_semver(candidate), parse_semver(current)) {
        (Some(cand), Some(curr)) => cand > curr,
        _ => false,
    }
}

/// Query GitHub Releases for a version newer than this binary (`CARGO_PKG_VERSION`).
/// Any network, HTTP, or parse error quietly yields `None`.
pub fn check_latest_release() -> Option<ReleaseUpdate> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .build();
    let agent: ureq::Agent = config.into();
    let mut resp = agent
        .get(LATEST_RELEASE_URL)
        .header("Accept", "application/vnd.github+json")
        .header(
            "User-Agent",
            concat!("Vopre/", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .ok()?;
    let body = resp.body_mut().read_to_string().ok()?;
    let rel: LatestRelease = serde_json::from_str(&body).ok()?;
    if rel.draft || rel.prerelease {
        return None;
    }
    if !is_newer_version(&rel.tag_name, env!("CARGO_PKG_VERSION")) {
        return None;
    }
    let clean = rel
        .tag_name
        .trim()
        .strip_prefix('v')
        .unwrap_or(rel.tag_name.trim())
        .to_string();
    Some(ReleaseUpdate {
        version: clean,
        url: rel.html_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison() {
        assert!(is_newer_version("v0.2.0", "0.1.0"));
        assert!(is_newer_version("0.1.1", "0.1.0"));
        assert!(is_newer_version("1.0.0", "0.9.9"));
        assert!(!is_newer_version("v0.1.0", "0.1.0"));
        assert!(!is_newer_version("0.0.9", "0.1.0"));
        assert!(!is_newer_version("not-a-version", "0.1.0"));
    }
}
