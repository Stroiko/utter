//! "Check for updates": only when the user clicks it, ask GitHub for Utter's latest release and,
//! if it's newer, download its installer, check it against the SHA-256 GitHub publishes for it,
//! and run it. Nothing here runs on its own: no background checks, no automatic updates.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// The GitHub repository releases come from ("owner/name"). `None` until the repository is public;
/// until then the button says there's nothing published yet.
pub const RELEASE_REPO: Option<&str> = None;

/// An update is downloading or starting. One at a time; Utter quits once it has started.
pub static INSTALLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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
    /// Can Utter install it itself? Only a release with one setup file and a published checksum.
    pub installable: bool,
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

/// A version: its numbers, and whether it's a pre-release ("-rc.1").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub numbers: Vec<u64>,
    /// The pre-release part ("rc.1"), if any.
    pub pre: Option<String>,
}

/// "v1.2.3", "1.2.3", "1.2.3-rc.1" or "1.2.3+build.5" (build metadata ignored). `None` for
/// anything else.
pub fn parse_version(v: &str) -> Option<Version> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let v = v.split('+').next().unwrap_or(v);
    let (core, pre) = match v.split_once('-') {
        Some((_, "")) => return None,
        Some((core, pre)) => (core, Some(pre.to_string())),
        None => (v, None),
    };
    let numbers: Option<Vec<u64>> = core.split('.').map(|p| p.parse().ok()).collect();
    numbers.filter(|p| !p.is_empty() && p.len() <= 4).map(|numbers| Version { numbers, pre })
}

/// Is `latest` a newer version than `current`? "1.2" and "1.2.0" are the same version, and a
/// release is newer than its own pre-releases ("0.2.0" over "0.2.0-rc.1").
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (Some(mut a), Some(mut b)) = (parse_version(latest), parse_version(current)) else {
        return false;
    };
    let n = a.numbers.len().max(b.numbers.len());
    a.numbers.resize(n, 0);
    b.numbers.resize(n, 0);
    if a.numbers != b.numbers {
        return a.numbers > b.numbers;
    }
    match (&a.pre, &b.pre) {
        (None, Some(_)) => true,
        (Some(x), Some(y)) => pre_release_newer(x, y),
        _ => false,
    }
}

/// SemVer pre-release order: dot-separated parts compared in turn, numbers by value, numbers
/// before words, and more parts newer when all shared ones are equal ("rc.2" > "rc.1" > "rc").
fn pre_release_newer(a: &str, b: &str) -> bool {
    use std::cmp::Ordering;
    let (xs, ys): (Vec<&str>, Vec<&str>) = (a.split('.').collect(), b.split('.').collect());
    for (x, y) in xs.iter().zip(&ys) {
        let order = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(m), Ok(n)) => m.cmp(&n),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => x.cmp(y),
        };
        if order != Ordering::Equal {
            return order == Ordering::Greater;
        }
    }
    xs.len() > ys.len()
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
        version: tag.trim().trim_start_matches(['v', 'V']).to_string(),
        page: v["html_url"].as_str().unwrap_or_default().to_string(),
        // Two setup files would be a guess; offer none and let the user pick on the page.
        installer: if installers.len() == 1 { installers.into_iter().next() } else { None },
    })
}

pub fn info(release: Option<&Release>) -> UpdateInfo {
    let newer = release.is_some_and(|r| is_newer(&r.version, CURRENT));
    UpdateInfo {
        current: CURRENT.to_string(),
        latest: release.map(|r| r.version.clone()),
        newer,
        notes_url: release.map(|r| r.page.clone()).filter(|p| is_release_page(p)),
        installable: newer && release.and_then(|r| r.installer.as_ref()).is_some_and(|i| i.sha256.is_some()),
    }
}

/// Is `url` a release page of Utter's own repository ("https://github.com/<repo>/releases/tag/...")?
pub fn is_release_page(url: &str) -> bool {
    let Some(repo) = RELEASE_REPO else {
        return false;
    };
    let prefix = format!("https://github.com/{repo}/releases/tag/");
    url.strip_prefix(&prefix)
        .is_some_and(|tag| {
            tag.starts_with(|c: char| c.is_ascii_alphanumeric())
                && tag.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
        })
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

/// Checks an installer's bytes, read from `file` (a handle the caller keeps open so the file can't
/// change before it runs): the size GitHub listed and the SHA-256 it published.
pub fn verify(file: &mut std::fs::File, installer: &Installer) -> anyhow::Result<()> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Seek};
    let expected = installer.sha256.as_deref().ok_or_else(no_checksum)?;
    let len = file.metadata()?.len();
    anyhow::ensure!(len == installer.size, "the download was incomplete ({len} of {} bytes)", installer.size);
    file.rewind()?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    anyhow::ensure!(actual == expected, "the downloaded installer didn't match its checksum");
    Ok(())
}

fn no_checksum() -> anyhow::Error {
    anyhow::anyhow!("GitHub didn't publish a checksum for this installer, so Utter won't run it. Download it from the release page instead.")
}

/// A downloaded, checked installer. The open handle lets other programs read the file but not
/// change, rename or delete it, so what runs is what was checked. Keep it until the installer has
/// started.
pub struct CheckedInstaller {
    path: PathBuf,
    lock: std::fs::File,
}

impl CheckedInstaller {
    /// Starts the installer. The path comes from the open handle (Windows' final path, with any
    /// links or junctions already resolved), so it names the very file that was checked.
    /// If Windows can't say where the checked file is, nothing runs: the download path might no
    /// longer lead to it.
    pub fn launch(self, args: &[&str]) -> anyhow::Result<()> {
        let path = final_path(&self.lock).ok_or_else(|| anyhow::anyhow!("couldn't confirm where the checked installer is"))?;
        std::process::Command::new(path).args(args).spawn()?;
        drop(self.lock);
        Ok(())
    }
}

#[cfg(windows)]
fn final_path(file: &std::fs::File) -> Option<PathBuf> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{GetFinalPathNameByHandleW, FILE_NAME_NORMALIZED};
    let mut buf = vec![0u16; 1024];
    let n = loop {
        // SAFETY: a valid, open file handle and a buffer of the stated length.
        let n = unsafe { GetFinalPathNameByHandleW(HANDLE(file.as_raw_handle()), &mut buf, FILE_NAME_NORMALIZED) } as usize;
        // Too small: `n` is the length needed, terminator included. Grow once and ask again.
        if n >= buf.len() && n <= 32_768 && buf.len() < n {
            buf = vec![0u16; n];
            continue;
        }
        break n;
    };
    if n == 0 || n >= buf.len() {
        return None;
    }
    let path = String::from_utf16(&buf[..n]).ok()?;
    Some(PathBuf::from(plain_drive_path(&path)))
}

/// `\\?\C:\dir\file` -> `C:\dir\file`: the same file (links are already resolved), in the form
/// installers expect. Other forms (`\\?\UNC\...`) are left as they are.
fn plain_drive_path(path: &str) -> &str {
    path.strip_prefix(r"\\?\").filter(|p| p.get(1..3) == Some(r":\")).unwrap_or(path)
}

#[cfg(not(windows))]
fn final_path(_: &std::fs::File) -> Option<PathBuf> {
    None
}

/// A new folder only this run created, under %LOCALAPPDATA%\Utter\updates.
fn fresh_dir() -> anyhow::Result<PathBuf> {
    use std::hash::{BuildHasher, Hasher};
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Utter").join("updates");
    std::fs::create_dir_all(&base)?;
    for _ in 0..8 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u32(std::process::id());
        let dir = base.join(format!("{:016x}", h.finish()));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    anyhow::bail!("couldn't make a folder for the download")
}

/// Opens `path` for reading while refusing anyone else write, rename or delete access.
fn open_locked(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0x1); // FILE_SHARE_READ only
    }
    options.open(path)
}

/// Downloads the installer into a fresh folder, then checks it through a locked handle.
pub fn download(installer: &Installer) -> anyhow::Result<CheckedInstaller> {
    use std::io::Write;
    anyhow::ensure!(installer.sha256.is_some(), no_checksum());
    anyhow::ensure!(installer.url.starts_with("https://github.com/"), "the installer isn't on GitHub");
    // Only a plain file name: never let the release choose where the file goes.
    let name = Path::new(&installer.name).file_name().ok_or_else(|| anyhow::anyhow!("bad installer name"))?;
    let dir = fresh_dir()?;
    let path = dir.join(name);
    let result = (|| -> anyhow::Result<CheckedInstaller> {
        let mut reader = agent().get(&installer.url).call()?.into_reader();
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
        std::io::copy(&mut reader, &mut file)?;
        file.flush()?;
        drop(file);
        let mut lock = open_locked(&path)?;
        verify(&mut lock, installer)?;
        Ok(CheckedInstaller { path: path.clone(), lock })
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    result
}

/// Deletes installers left from earlier updates (each lives in its own folder).
pub fn clean_old_downloads() {
    if INSTALLING.load(std::sync::atomic::Ordering::SeqCst) {
        return; // that download is in use
    }
    if let Some(base) = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Utter").join("updates")) {
        clean_downloads_in(&base);
    }
}

/// Deletes only what `download` makes: a folder named by 16 hex digits holding "*-setup.exe"
/// files. Anything else in there (someone's own files) stays, and a folder with it stays too.
fn clean_downloads_in(base: &Path) {
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    for dir in entries.flatten().map(|e| e.path()) {
        let ours = dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.len() == 16 && n.chars().all(|c| c.is_ascii_hexdigit()));
        if !ours || !dir.is_dir() {
            continue;
        }
        for file in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()) {
            let installer = file.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_ascii_lowercase().ends_with("-setup.exe"));
            if installer && file.is_file() {
                let _ = std::fs::remove_file(&file);
            }
        }
        let _ = std::fs::remove_dir(&dir); // only if now empty
    }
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
        assert!(is_newer("v0.2.0+build.1", "0.1.0"), "build metadata is ignored");
        assert!(is_newer("0.2.0", "0.2.0-rc.1"), "a release beats its own pre-release");
        assert!(!is_newer("0.2.0-rc.1", "0.2.0"));
        assert!(!is_newer("latest", "0.1.0"));
        assert!(is_newer("0.2.0-rc.2", "0.2.0-rc.1"));
        assert!(is_newer("0.2.0-rc.10", "0.2.0-rc.9"), "numbers by value");
        assert!(is_newer("0.2.0-rc.1", "0.2.0-rc"), "more parts");
        assert!(is_newer("0.2.0-beta", "0.2.0-alpha"));
        assert!(!is_newer("0.2.0-rc.1", "0.2.0-rc.1"));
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
        assert!(i.installable, "one setup file with a checksum");
        let no_digest = SETUP.replace("\"digest\"", "\"x\"");
        assert!(!info(Some(&parse_release(&release_json("v99.0.0", &no_digest)).unwrap())).installable);
    }

    #[test]
    fn verify_checks_size_and_checksum_and_needs_a_checksum() {
        let dir = std::env::temp_dir().join(format!("utter-update-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("setup.exe");
        std::fs::write(&path, b"hello").unwrap();
        let mut file = open_locked(&path).unwrap();
        let good = parse_release(&release_json("v0.2.0", SETUP)).unwrap().installer.unwrap();
        verify(&mut file, &good).unwrap();
        let wrong = Installer { sha256: Some("0".repeat(64)), ..good.clone() };
        assert!(verify(&mut file, &wrong).is_err());
        let short = Installer { size: 9, ..good.clone() };
        assert!(verify(&mut file, &short).is_err());
        let unchecked = Installer { sha256: None, ..good };
        assert!(verify(&mut file, &unchecked).is_err());
        drop(file);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_installer_cant_be_changed_or_deleted() {
        let dir = std::env::temp_dir().join(format!("utter-update-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("setup.exe");
        std::fs::write(&path, b"hello").unwrap();
        let lock = open_locked(&path).unwrap();
        assert!(std::fs::OpenOptions::new().write(true).open(&path).is_err(), "no writing");
        assert!(std::fs::remove_file(&path).is_err(), "no deleting");
        assert!(std::fs::rename(&path, dir.join("x.exe")).is_err(), "no renaming");
        assert!(std::fs::read(&path).is_ok(), "reading (and so running) is fine");
        drop(lock);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_final_path_loses_its_verbatim_prefix_only_on_a_drive() {
        assert_eq!(plain_drive_path(r"\\?\C:\Users\a\setup.exe"), r"C:\Users\a\setup.exe");
        assert_eq!(plain_drive_path(r"\\?\UNC\server\share\setup.exe"), r"\\?\UNC\server\share\setup.exe");
    }

    #[cfg(windows)]
    #[test]
    fn the_final_path_names_the_open_file() {
        let dir = std::env::temp_dir().join(format!("utter-update-final-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("setup.exe");
        std::fs::write(&path, b"x").unwrap();
        let file = open_locked(&path).unwrap();
        let found = final_path(&file).unwrap();
        assert_eq!(std::fs::canonicalize(&found).unwrap(), std::fs::canonicalize(&path).unwrap());
        assert!(!found.to_string_lossy().starts_with(r"\\?\"));
        drop(file);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cleaning_removes_only_old_installers() {
        let base = std::env::temp_dir().join(format!("utter-update-clean-{}", std::process::id()));
        let ours = base.join("0123456789abcdef");
        let mixed = base.join("fedcba9876543210");
        let other = base.join("my-profile");
        for d in [&ours, &mixed, &other] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(ours.join("Utter_0.2.0_x64-setup.exe"), b"x").unwrap();
        std::fs::write(mixed.join("Utter_0.2.0_x64-setup.exe"), b"x").unwrap();
        std::fs::write(mixed.join("utter.db"), b"keep").unwrap();
        std::fs::write(other.join("utter.db"), b"keep").unwrap();
        clean_downloads_in(&base);
        assert!(!ours.exists(), "an old download goes");
        assert!(mixed.join("utter.db").exists() && !mixed.join("Utter_0.2.0_x64-setup.exe").exists());
        assert!(other.join("utter.db").exists(), "anything else stays");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn only_this_repositorys_release_pages_open() {
        assert!(!is_release_page("https://github.com/someone/else/releases/tag/v1"));
        assert!(!is_release_page("https://github.com/x/y/releases/download/v1/a.exe"));
        if let Some(repo) = RELEASE_REPO {
            assert!(!is_release_page(&format!("https://github.com/{repo}/releases/tag/..")));
        }
        if let Some(repo) = RELEASE_REPO {
            assert!(is_release_page(&format!("https://github.com/{repo}/releases/tag/v0.2.0")));
            assert!(!is_release_page(&format!("https://github.com/{repo}/releases/tag/v0.2.0\" & calc")));
        }
    }

    #[test]
    fn nothing_is_asked_while_no_repository_is_set() {
        if RELEASE_REPO.is_none() {
            assert_eq!(fetch_latest().unwrap(), None);
        }
    }
}
