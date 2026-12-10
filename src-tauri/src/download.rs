//! Downloads a large file (a model) with progress, cancel and a checksum check.

use std::path::Path;
use std::sync::atomic::AtomicBool;

pub fn sha256_file(path: &Path) -> anyhow::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Checks a finished download and moves it into place. A bad file is deleted, never used.
pub fn finish_download(part: &Path, dest: &Path, expected_len: u64, expected_sha256: &str) -> anyhow::Result<()> {
    let check = || -> anyhow::Result<()> {
        let len = std::fs::metadata(part)?.len();
        anyhow::ensure!(len == expected_len, "the download was incomplete ({len} of {expected_len} bytes)");
        anyhow::ensure!(sha256_file(part)? == expected_sha256, "the downloaded file didn't match its checksum");
        Ok(())
    };
    // `rename` replaces an existing `dest`. If the check or the move fails (say, antivirus holds
    // the file), the download is deleted rather than left behind.
    let result = check().and_then(|()| std::fs::rename(part, dest).map_err(Into::into));
    if result.is_err() {
        let _ = std::fs::remove_file(part);
    }
    result
}

/// Downloads `url` to `dest`, reporting (bytes so far, total). Stops early when `cancel` is set.
/// The file is checked against `bytes` and `sha256` before it's moved into place; any failure
/// leaves no partial file behind.
pub fn download_to(
    url: &str,
    dest: &Path,
    bytes: u64,
    sha256: &str,
    progress: &mut dyn FnMut(u64, u64),
    cancel: &AtomicBool,
) -> anyhow::Result<()> {
    use std::io::{Read, Write};
    use std::sync::atomic::Ordering;
    let dir = dest.parent().ok_or_else(|| anyhow::anyhow!("bad download path"))?;
    std::fs::create_dir_all(dir)?;
    let part = dest.with_extension("part");
    let result = (|| -> anyhow::Result<()> {
        // No overall deadline (a slow connection may take a long time); give up only when the
        // connection can't be made or stalls.
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(std::time::Duration::from_secs(15))
            .timeout_read(std::time::Duration::from_secs(60))
            .build();
        let response = agent.get(url).call()?;
        let mut reader = response.into_reader();
        let mut file = std::fs::File::create(&part)?;
        let mut buf = vec![0u8; 1 << 16];
        let mut done = 0u64;
        loop {
            anyhow::ensure!(!cancel.load(Ordering::Relaxed), "download cancelled");
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            done += n as u64;
            // A server sending more than the file's size is wrong; stop rather than fill the disk.
            anyhow::ensure!(done <= bytes, "the download was larger than expected");
            file.write_all(&buf[..n])?;
            progress(done, bytes);
        }
        file.flush()?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    finish_download(&part, dest, bytes, sha256)
}
