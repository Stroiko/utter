//! Saved audio is kept 7 days (marked test clips until unmarked), and deleted on request.

use std::collections::HashSet;
use std::path::Path;

use crate::store::Store;

pub const AUDIO_RETENTION_SECS: i64 = 7 * 86_400;

fn remove_file(audio_dir: &Path, name: &str) -> bool {
    match std::fs::remove_file(audio_dir.join(name)) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => {
            log::warn!("history: could not delete a saved clip: {e}");
            false
        }
    }
}

/// Only names Utter writes (`<id>.wav`), so a folder that also holds the user's own recordings is
/// never swept.
fn is_utter_clip_name(name: &str) -> bool {
    name.strip_suffix(".wav").is_some_and(|stem| !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_digit()))
}

/// Deletes clips older than 7 days that aren't marked for testing, and any `.wav` in `audio_dir`
/// that no dictation references (left by a crash or a deleted row). Returns files deleted.
pub fn purge_audio(store: &Store, audio_dir: &Path, now: i64) -> anyhow::Result<usize> {
    let mut deleted = 0;
    let mut referenced = HashSet::new();
    for (id, name, created_at, for_testing) in store.audio_files()? {
        if !for_testing && now - created_at >= AUDIO_RETENTION_SECS {
            store.set_audio_file(id, None)?;
            deleted += remove_file(audio_dir, &name) as usize;
        } else {
            referenced.insert(name);
        }
    }
    let entries = match std::fs::read_dir(audio_dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(deleted),
        Err(e) => return Err(e.into()),
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_utter_clip_name(&name) && !referenced.contains(&name) {
            deleted += remove_file(audio_dir, &name) as usize;
        }
    }
    Ok(deleted)
}

/// Turns audio saving off and deletes every saved clip that isn't marked for testing.
pub fn turn_off_audio(store: &Store, audio_dir: &Path) -> anyhow::Result<usize> {
    store.set_save_audio(false)?;
    let mut deleted = 0;
    for (id, name, _, for_testing) in store.audio_files()? {
        if !for_testing {
            store.set_audio_file(id, None)?;
            deleted += remove_file(audio_dir, &name) as usize;
        }
    }
    Ok(deleted)
}

/// Deletes a dictation and its saved audio.
pub fn delete(store: &Store, audio_dir: &Path, id: i64) -> anyhow::Result<()> {
    if let Some(name) = store.delete_dictation(id)? {
        remove_file(audio_dir, &name);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::record::tests::{finished, TempDir};
    use crate::history::record;

    const DAY: i64 = 86_400;
    const NOW: i64 = 100 * DAY;

    fn clip(s: &Store, dir: &Path, at: i64) -> i64 {
        record(s, dir, &finished(&[0.1; 160]), at).unwrap().id
    }

    fn has_file(dir: &Path, id: i64) -> bool {
        dir.join(format!("{id}.wav")).exists()
    }

    #[test]
    fn purge_deletes_old_unmarked_keeps_recent_and_marked() {
        let dir = TempDir::new("purge");
        let s = Store::open_in_memory().unwrap();
        s.set_save_audio(true).unwrap();
        let old = clip(&s, &dir.0, NOW - 8 * DAY);
        let old_marked = clip(&s, &dir.0, NOW - 8 * DAY);
        let recent = clip(&s, &dir.0, NOW - DAY);
        s.set_for_testing(old_marked, true).unwrap();
        assert_eq!(purge_audio(&s, &dir.0, NOW).unwrap(), 1);
        assert!(!has_file(&dir.0, old) && has_file(&dir.0, old_marked) && has_file(&dir.0, recent));
        assert!(!s.dictation(old).unwrap().unwrap().has_audio);
        assert!(s.dictation(old_marked).unwrap().unwrap().has_audio);
    }

    #[test]
    fn purge_deletes_orphan_files() {
        let dir = TempDir::new("orphan");
        let s = Store::open_in_memory().unwrap();
        s.set_save_audio(true).unwrap();
        let kept = clip(&s, &dir.0, NOW);
        std::fs::write(dir.0.join("999.wav"), b"x").unwrap();
        std::fs::write(dir.0.join("notes.txt"), b"x").unwrap();
        std::fs::write(dir.0.join("my song.wav"), b"x").unwrap();
        assert_eq!(purge_audio(&s, &dir.0, NOW).unwrap(), 1);
        assert!(!dir.0.join("999.wav").exists());
        assert!(dir.0.join("notes.txt").exists());
        assert!(dir.0.join("my song.wav").exists(), "only files Utter could have written are swept");
        assert!(has_file(&dir.0, kept));
    }

    #[test]
    fn purge_with_no_audio_dir_is_fine() {
        let dir = TempDir::new("nodir");
        let s = Store::open_in_memory().unwrap();
        assert_eq!(purge_audio(&s, &dir.0, NOW).unwrap(), 0);
    }

    #[test]
    fn turn_off_audio_deletes_unmarked_now() {
        let dir = TempDir::new("off");
        let s = Store::open_in_memory().unwrap();
        s.set_save_audio(true).unwrap();
        let a = clip(&s, &dir.0, NOW);
        let marked = clip(&s, &dir.0, NOW);
        s.set_for_testing(marked, true).unwrap();
        assert_eq!(turn_off_audio(&s, &dir.0).unwrap(), 1);
        assert!(!s.save_audio().unwrap());
        assert!(!has_file(&dir.0, a) && has_file(&dir.0, marked));
        assert!(!s.dictation(a).unwrap().unwrap().has_audio);
    }

    #[test]
    fn delete_removes_row_and_file() {
        let dir = TempDir::new("del");
        let s = Store::open_in_memory().unwrap();
        s.set_save_audio(true).unwrap();
        let a = clip(&s, &dir.0, NOW);
        delete(&s, &dir.0, a).unwrap();
        assert!(s.dictation(a).unwrap().is_none());
        assert!(!has_file(&dir.0, a));
    }
}
