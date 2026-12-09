//! "Check for updates": only when the user clicks it, ask GitHub for Utter's latest release and,
//! if it's newer, download its installer, check it against the SHA-256 GitHub publishes for it,
//! and run it. Nothing here runs on its own: no background checks, no automatic updates.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// The GitHub repository releases come from ("owner/name"). `None` until the repository is public;
/// until then the button says there's nothing published yet.
pub const RELEASE_REPO: Option<&str> = None;

/// The version of this build, from Cargo.toml.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateInfo {
    pub current: String,
    /// The latest release's version (without the "v"), if releases are published.
    pub latest: Option<String>,
    /// Is `latest` newer than this build?
    pub newer: bool,
    /// The release page, for "what's new".
    pub notes_url: Option<String>,
}

/// The latest release, as much of it as Utter needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub page: String,
    pub installer: Option<Installer>,
}

/// The release's Windows setup file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installer {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Lowercase hex, from GitHub's "sha256:..." digest. `None` if GitHub didn't give one.
    pub sha256: Option<String>,
}

/// "v1.2.3" or "1.2.3" -> [1, 2, 3]. `None` for anything else (pre-release tags included).
pub fn parse_version(v: &str) -> Option<Vec<u64>> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let parts: Option<Vec<u64>> = v.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| !p.is_empty() && p.len() <= 4)
}

/// Is `latest` a newer version than `current`? "1.2" and "1.2.0" are the same version.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (Some(mut a), Some(mut b)) = (parse_version(latest), parse_version(current)) else {
        return false;
    };
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// Reads GitHub's "latest release" JSON. The installer is the one asset whose name ends in
/// "-setup.exe" (what Tauri's NSIS bundle is called).
pub fn parse_release(json: &str) -> anyhow::Result<Release> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let tag = v["tag_name"].as_str().ok_or_else(|| anyhow::anyhow!("the release has no version tag"))?;
    anyhow::ensure!(parse_version(tag).is_some(), "the release's version tag isn't a version: {tag}");
    let installers: Vec<Installer> = v["assets"]
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or_default()
        .iter()
        .filter_map(|a| {
            let name = a["name"].as_str()?;
            if !name.to_ascii_lowercase().ends_with("-setup.exe") {
                return None;
            }
            Some(Installer {
                name: name.to_string(),
                url: a["browser_download_url"].as_str()?.to_string(),
                size: a["size"].as_u64()?,
                sha256: a["digest"]
                    .as_str()
                    .and_then(|d| d.strip_prefix("sha256:"))
                    .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
                    .map(str::to_ascii_lowercase),
            })
        })
        .collect();
    Ok(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        page: v["html_url"].as_str().unwrap_or_default().to_string(),
        // Two setup files would be a guess; offer none and let the user pick on the page.
        installer: if installers.len() == 1 { installers.into_iter().next() } else { None },
    })
}

pub fn info(release: Option<&Release>) -> UpdateInfo {
    UpdateInfo {
        current: CURRENT.to_string(),
        latest: release.map(|r| r.version.clone()),
        newer: release.is_some_and(|r| is_newer(&r.version, CURRENT)),
        notes_url: release.map(|r| r.page.clone()).filter(|p| p.starts_with("https://github.com/")),
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(15))
        .timeout_read(std::time::Duration::from_secs(60))
        // GitHub's API requires a User-Agent; a generic one, nothing about the user.
        .user_agent(concat!("Utter/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// Asks GitHub for the latest release. `None` while no repository is set.
pub fn fetch_latest() -> anyhow::Result<Option<Release>> {
    let Some(repo) = RELEASE_REPO else {
        return Ok(None);
    };
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let response = agent().get(&url).set("Accept", "application/vnd.github+json").call();
    match response {
        Ok(r) => Ok(Some(parse_release(&r.into_string()?)?)),
        // No release published yet.
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(e) => Err(anyhow::anyhow!("couldn't reach GitHub: {e}")),
    }
}

/// Checks a downloaded installer: the size GitHub listed and the SHA-256 it published. A release
/// without a published SHA-256 isn't installed: there would be nothing to check the file against.
pub fn verify(file: &Path, installer: &Installer) -> anyhow::Result<()> {
    let expected = installer
        .sha256
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("GitHub didn't publish a checksum for this installer, so Utter won't run it. Download it from the release page instead."))?;
    let len = std::fs::metadata(file)?.len();
    anyhow::ensure!(len == installer.size, "the download was incomplete ({len} of {} bytes)", installer.size);
    anyhow::ensure!(crate::formatting::model::sha256_file(file)? == expected, "the downloaded installer didn't match its checksum");
    Ok(())
}

/// Downloads the installer into a fresh folder under %TEMP% and checks it. Returns its path.
pub fn download(installer: &Installer) -> anyhow::Result<PathBuf> {
    use std::io::Write;
    anyhow::ensure!(installer.url.starts_with("https://github.com/"), "the installer isn't on GitHub");
    // Only a plain file name: never let the release choose where the file goes.
    let name = Path::new(&installer.name).file_name().ok_or_else(|| anyhow::anyhow!("bad installer name"))?;
    let dir = std::env::temp_dir().join(format!("utter-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(name);
    let result = (|| -> anyhow::Result<()> {
        let mut reader = agent().get(&installer.url).call()?.into_reader();
        let mut file = std::fs::File::create(&path)?;
        std::io::copy(&mut reader, &mut file)?;
        file.flush()?;
        drop(file);
        verify(&path, installer)
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release_json(tag: &str, assets: &str) -> String {
        format!(r#"{{"tag_name":"{tag}","html_url":"https://github.com/o/utter/releases/tag/{tag}","assets":[{assets}]}}"#)
    }

    const SETUP: &str = r#"{"name":"Utter_0.2.0_x64-setup.exe","browser_download_url":"https://github.com/o/utter/releases/download/v0.2.0/Utter_0.2.0_x64-setup.exe","size":5,"digest":"sha256:2CF24DBA5FB0A30E26E83B2AC5B9E29E1B161E5C1FA7425E73043362938B9824"}"#;

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.10.0", "0.9.9"), "not string order");
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.1", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("v0.2.0-beta", "0.1.0"), "not a plain version: ignored");
    }

    #[test]
    fn reads_the_release_and_its_installer() {
        let r = parse_release(&release_json("v0.2.0", SETUP)).unwrap();
        assert_eq!(r.version, "0.2.0");
        let i = r.installer.unwrap();
        assert_eq!(i.name, "Utter_0.2.0_x64-setup.exe");
        assert_eq!(i.size, 5);
        assert_eq!(i.sha256.as_deref(), Some("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"));
    }

    #[test]
    fn no_setup_file_or_two_of_them_means_no_installer() {
        let msi = r#"{"name":"Utter.msi","browser_download_url":"https://github.com/x","size":1}"#;
        assert_eq!(parse_release(&release_json("v0.2.0", msi)).unwrap().installer, None);
        let two = format!("{SETUP},{SETUP}");
        assert_eq!(parse_release(&release_json("v0.2.0", &two)).unwrap().installer, None);
    }

    #[test]
    fn a_bad_tag_is_an_error() {
        assert!(parse_release(&release_json("latest", SETUP)).is_err());
    }

    #[test]
    fn the_info_says_whether_to_offer_the_update() {
        let newer = parse_release(&release_json("v99.0.0", SETUP)).unwrap();
        let i = info(Some(&newer));
        assert!(i.newer);
        assert_eq!(i.latest.as_deref(), Some("99.0.0"));
        assert!(!info(None).newer);
        let same = parse_release(&release_json(&format!("v{CURRENT}"), SETUP)).unwrap();
        assert!(!info(Some(&same)).newer);
    }

    #[test]
    fn verify_checks_size_and_checksum_and_needs_a_checksum() {
        let dir = std::env::temp_dir().join(format!("utter-update-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("setup.exe");
        std::fs::write(&file, b"hello").unwrap();
        let good = parse_release(&release_json("v0.2.0", SETUP)).unwrap().installer.unwrap();
        verify(&file, &good).unwrap();
        let wrong = Installer { sha256: Some("0".repeat(64)), ..good.clone() };
        assert!(verify(&file, &wrong).is_err());
        let short = Installer { size: 9, ..good.clone() };
        assert!(verify(&file, &short).is_err());
        let unsigned = Installer { sha256: None, ..good };
        assert!(verify(&file, &unsigned).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_is_asked_while_no_repository_is_set() {
        if RELEASE_REPO.is_none() {
            assert_eq!(fetch_latest().unwrap(), None);
        }
    }
}
