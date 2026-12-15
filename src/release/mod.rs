//! Whether a newer release is out, for a copy the shell or PowerShell
//! installer put in place: only those have `sonora-tui-update` beside them
//! to install it. A copy from Homebrew, Nix, the AUR or a checkout is
//! updated some other way, so it is never told to run that.

const LATEST: &str = "https://github.com/ColinTenaguillo/sonora-tui/releases/latest";

/// The tag of the latest release when it is newer than this build. None
/// otherwise, or when GitHub cannot be reached: being offline is not worth
/// a word at start.
pub async fn newer() -> Option<String> {
    // GitHub redirects the latest release's page to its tag's: the URL it
    // ends on names the tag, without the API and its hourly quota.
    let answer = crate::config::http()
        .head(LATEST)
        .send()
        .await
        .inspect_err(|error| tracing::info!("release: the latest could not be read: {error}"))
        .ok()?;
    newer_tag(answer.url(), env!("CARGO_PKG_VERSION"))
}

/// Whether `sonora-tui-update` sits beside this binary, as the installer
/// puts it: the only copies worth checking for.
pub fn can_update() -> bool {
    let name = format!("sonora-tui-update{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe().is_ok_and(|exe| exe.with_file_name(name).exists())
}

/// The tag (`v1.2.3`) the latest release's URL ends on, when it names a
/// later version than `current` (`1.2.2`). Anything else, such as the
/// `latest` of a repository with no release, is none.
fn newer_tag(url: &reqwest::Url, current: &str) -> Option<String> {
    let tag = url.path_segments()?.next_back()?;
    (version(tag)? > version(current)?).then(|| tag.to_owned())
}

fn version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text
        .trim_start_matches('v')
        .split('.')
        .map(|p| p.parse().ok());
    Some((parts.next()??, parts.next()??, parts.next()??))
}

#[cfg(test)]
mod tests {
    fn newer_tag(ending: &str, current: &str) -> Option<String> {
        let url = format!("https://github.com/ColinTenaguillo/sonora-tui/releases/{ending}");
        super::newer_tag(&url.parse().unwrap(), current)
    }

    #[test]
    fn only_a_later_version_is_newer() {
        assert_eq!(
            newer_tag("tag/v0.33.0", "0.32.0").as_deref(),
            Some("v0.33.0")
        );
        assert_eq!(
            newer_tag("tag/v0.32.1", "0.32.0").as_deref(),
            Some("v0.32.1")
        );
        assert_eq!(newer_tag("tag/v1.0.0", "0.32.0").as_deref(), Some("v1.0.0"));
        // Compared as numbers: 10 comes after 9.
        assert_eq!(
            newer_tag("tag/v0.10.0", "0.9.0").as_deref(),
            Some("v0.10.0")
        );
        assert_eq!(newer_tag("tag/v0.32.0", "0.32.0"), None);
        assert_eq!(newer_tag("tag/v0.31.9", "0.32.0"), None);
        assert_eq!(newer_tag("latest", "0.32.0"), None);
    }
}
