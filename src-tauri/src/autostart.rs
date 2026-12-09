//! Start with Windows. On by default: the first time the installed app runs for a Windows user,
//! Utter adds itself to that user's sign-in programs. After that the user's choice stands, whether
//! made in Settings or in Task Manager's Startup apps.
//!
//! Everything lives in this user's registry (HKCU), never the all-users key: the Run value itself,
//! and a marker saying the default was applied. Uninstalling removes both (windows/hooks.nsh), so a
//! reinstall starts fresh with the default on.

/// The command-line flag Windows passes when it starts Utter at sign-in.
pub const LOGIN_FLAG: &str = "--autostart";

/// Where "start at sign-in" is recorded. `RunKey` is the real one; tests use a fake.
pub trait StartupEntry {
    /// Is there a Run value for Utter?
    fn exists(&self) -> anyhow::Result<bool>;
    /// Not switched off in Task Manager's Startup apps?
    fn approved(&self) -> anyhow::Result<bool>;
    /// Writes the Run value, pointing at the running exe. Leaves Task Manager's switch alone.
    fn write(&self) -> anyhow::Result<()>;
    /// Clears a Task Manager "disabled", so a written entry runs.
    fn approve(&self) -> anyhow::Result<()>;
    /// Deletes the Run value and any Task Manager override.
    fn remove(&self) -> anyhow::Result<()>;
    fn default_applied(&self) -> anyhow::Result<bool>;
    fn mark_default_applied(&self) -> anyhow::Result<()>;
}

/// At each start of the installed app: the first time for this Windows user, turn Start with
/// Windows on; after that, if it's on, point it at this exe (an update may have moved it).
/// Dev builds (`release` false) never touch it, so a debug exe in `target/` is never registered.
pub fn on_start(entry: &dyn StartupEntry, release: bool) -> anyhow::Result<()> {
    if !release {
        return Ok(());
    }
    if !entry.default_applied()? {
        entry.write()?;
        entry.mark_default_applied()?;
        log::info!("autostart: on by default");
    } else if entry.exists()? {
        entry.write()?;
    }
    Ok(())
}

/// Will Windows start Utter at sign-in?
pub fn is_on(entry: &dyn StartupEntry) -> anyhow::Result<bool> {
    Ok(entry.exists()? && entry.approved()?)
}

/// Turns Start with Windows on or off and returns whether it's on now.
pub fn set(entry: &dyn StartupEntry, on: bool) -> anyhow::Result<bool> {
    if on {
        entry.write()?;
        entry.approve()?;
    } else {
        entry.remove()?;
    }
    // A choice made here counts as the user's: the default must not override it later.
    entry.mark_default_applied()?;
    let now = is_on(entry)?;
    log::info!("autostart: {}", if now { "on" } else { "off" });
    Ok(now)
}

/// Did Windows start Utter at sign-in (rather than the user opening it)?
pub fn launched_at_login(args: impl IntoIterator<Item = String>) -> bool {
    args.into_iter().any(|a| a == LOGIN_FLAG)
}

/// Whether Windows started this run at sign-in. Managed as app state.
pub struct LoginLaunch(pub bool);

/// The Run value's name. windows/hooks.nsh deletes it on uninstall, so keep them equal.
pub const ENTRY_NAME: &str = "Utter";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// Utter's own key, for the default-applied marker (also deleted on uninstall).
const UTTER_KEY: &str = r"Software\Utter";
const DEFAULT_APPLIED: &str = "AutostartDefaultApplied";

/// This user's Run key (HKCU).
pub struct RunKey;

fn not_found(e: &windows_result::Error) -> bool {
    e.code().0 as u32 == 0x8007_0002 // HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)
}

/// Deletes a value; a value or key that's already gone is fine.
fn remove_value(path: &str, name: &str) -> anyhow::Result<()> {
    match windows_registry::CURRENT_USER.options().write().open(path).and_then(|k| k.remove_value(name)) {
        Err(e) if !not_found(&e) => Err(e.into()),
        _ => Ok(()),
    }
}

fn has_value(path: &str, name: &str) -> anyhow::Result<bool> {
    match windows_registry::CURRENT_USER.open(path).and_then(|k| k.get_value(name)) {
        Ok(_) => Ok(true),
        Err(e) if not_found(&e) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

impl StartupEntry for RunKey {
    fn exists(&self) -> anyhow::Result<bool> {
        has_value(RUN, ENTRY_NAME)
    }
    fn approved(&self) -> anyhow::Result<bool> {
        // Task Manager stores 12 bytes; an odd first byte (0x03) means switched off.
        match windows_registry::CURRENT_USER.open(APPROVED).and_then(|k| k.get_value(ENTRY_NAME)) {
            Ok(v) => Ok(v.first().is_none_or(|b| b & 1 == 0)),
            Err(e) if not_found(&e) => Ok(true),
            Err(e) => Err(e.into()),
        }
    }
    fn write(&self) -> anyhow::Result<()> {
        let exe = std::env::current_exe()?;
        let command = format!("\"{}\" {LOGIN_FLAG}", exe.display());
        windows_registry::CURRENT_USER.create(RUN)?.set_string(ENTRY_NAME, command)?;
        Ok(())
    }
    fn approve(&self) -> anyhow::Result<()> {
        remove_value(APPROVED, ENTRY_NAME)
    }
    fn remove(&self) -> anyhow::Result<()> {
        remove_value(RUN, ENTRY_NAME)?;
        remove_value(APPROVED, ENTRY_NAME)
    }
    fn default_applied(&self) -> anyhow::Result<bool> {
        has_value(UTTER_KEY, DEFAULT_APPLIED)
    }
    fn mark_default_applied(&self) -> anyhow::Result<()> {
        windows_registry::CURRENT_USER.create(UTTER_KEY)?.set_u32(DEFAULT_APPLIED, 1)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct Fake {
        /// The exe the Run value points at, if any.
        run: RefCell<Option<String>>,
        disabled_in_task_manager: Cell<bool>,
        applied: Cell<bool>,
        exe: RefCell<String>,
        broken: bool,
    }

    impl Fake {
        fn at(exe: &str) -> Self {
            let f = Fake::default();
            *f.exe.borrow_mut() = exe.into();
            f
        }
    }

    impl StartupEntry for Fake {
        fn exists(&self) -> anyhow::Result<bool> {
            Ok(self.run.borrow().is_some())
        }
        fn approved(&self) -> anyhow::Result<bool> {
            Ok(!self.disabled_in_task_manager.get())
        }
        fn write(&self) -> anyhow::Result<()> {
            if self.broken {
                anyhow::bail!("registry unavailable");
            }
            *self.run.borrow_mut() = Some(self.exe.borrow().clone());
            Ok(())
        }
        fn approve(&self) -> anyhow::Result<()> {
            self.disabled_in_task_manager.set(false);
            Ok(())
        }
        fn remove(&self) -> anyhow::Result<()> {
            *self.run.borrow_mut() = None;
            self.disabled_in_task_manager.set(false);
            Ok(())
        }
        fn default_applied(&self) -> anyhow::Result<bool> {
            Ok(self.applied.get())
        }
        fn mark_default_applied(&self) -> anyhow::Result<()> {
            self.applied.set(true);
            Ok(())
        }
    }

    #[test]
    fn the_first_release_run_turns_it_on() {
        let f = Fake::at("C:/Utter/utter.exe");
        on_start(&f, true).unwrap();
        assert!(is_on(&f).unwrap());
    }

    #[test]
    fn after_the_first_run_the_users_choice_stands() {
        let f = Fake::at("C:/Utter/utter.exe");
        on_start(&f, true).unwrap();
        set(&f, false).unwrap();
        on_start(&f, true).unwrap();
        assert!(!is_on(&f).unwrap(), "turned off stays off");
    }

    #[test]
    fn turning_it_off_before_the_default_ran_still_counts() {
        let f = Fake::at("C:/Utter/utter.exe");
        set(&f, false).unwrap();
        on_start(&f, true).unwrap();
        assert!(!is_on(&f).unwrap());
    }

    #[test]
    fn dev_builds_never_register() {
        let f = Fake::at("C:/dev/target/debug/utter.exe");
        on_start(&f, false).unwrap();
        assert!(!f.exists().unwrap());
        assert!(!f.applied.get(), "a dev run doesn't use up the first-run default");
    }

    #[test]
    fn a_failed_default_is_tried_again_next_run() {
        let broken = Fake { broken: true, ..Fake::at("x") };
        assert!(on_start(&broken, true).is_err());
        assert!(!broken.applied.get());
    }

    #[test]
    fn each_start_points_the_entry_at_the_running_exe() {
        let f = Fake::at("C:/Temp/utter.exe");
        on_start(&f, true).unwrap();
        *f.exe.borrow_mut() = "C:/Program Files/Utter/utter.exe".into();
        on_start(&f, true).unwrap();
        assert_eq!(f.run.borrow().as_deref(), Some("C:/Program Files/Utter/utter.exe"));
    }

    #[test]
    fn a_task_manager_off_is_respected() {
        let f = Fake::at("C:/Utter/utter.exe");
        on_start(&f, true).unwrap();
        f.disabled_in_task_manager.set(true);
        on_start(&f, true).unwrap();
        assert!(!is_on(&f).unwrap(), "starting Utter doesn't undo Task Manager");
        assert!(set(&f, true).unwrap(), "the Settings switch does");
    }

    #[test]
    fn login_launch_is_told_apart_by_its_flag() {
        assert!(launched_at_login(["utter.exe".into(), "--autostart".into()]));
        assert!(!launched_at_login(["utter.exe".to_string()]));
    }
}
