//! Start with Windows. On by default: the first time the installed app runs for a Windows user,
//! Utter adds itself to that user's sign-in programs. After that the user's choice stands, whether
//! made in Settings or in Task Manager's Startup apps.
//!
//! Everything lives in this user's registry (HKCU), never the all-users key: the Run value itself,
//! and the user's choice (on or off). Uninstalling removes the Run value (windows/hooks.nsh) but
//! keeps the choice, so an upgrade or reinstall restores the entry only if the user had it on.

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
    /// The user's saved choice; `None` until Utter has run once for this Windows user.
    fn choice(&self) -> anyhow::Result<Option<bool>>;
    fn save_choice(&self, on: bool) -> anyhow::Result<()>;
}

/// At each start of the installed app. The first time for this Windows user the choice becomes
/// "on". While it's on, the entry is (re)written to point at this exe, which also restores it
/// after an uninstall-and-reinstall upgrade; a Task Manager "disabled" is left alone. Dev builds
/// and test copies (`installed` false) never touch it, so no exe in `target/` or a temp folder is
/// ever registered.
pub fn on_start(entry: &dyn StartupEntry, installed: bool) -> anyhow::Result<()> {
    if !installed {
        return Ok(());
    }
    let on = match entry.choice()? {
        Some(on) => on,
        None => {
            log::info!("autostart: on by default");
            true
        }
    };
    if on {
        entry.write()?;
    }
    entry.save_choice(on)
}

/// Will Windows start Utter at sign-in?
pub fn is_on(entry: &dyn StartupEntry) -> anyhow::Result<bool> {
    Ok(entry.exists()? && entry.approved()?)
}

/// Turns Start with Windows on or off, remembers the choice, and returns whether it's on now.
pub fn set(entry: &dyn StartupEntry, on: bool) -> anyhow::Result<bool> {
    if on {
        entry.write()?;
        entry.approve()?;
    } else {
        entry.remove()?;
    }
    entry.save_choice(on)?;
    let now = is_on(entry)?;
    log::info!("autostart: {}", if now { "on" } else { "off" });
    Ok(now)
}

/// Is this a test copy with its own data folder (scripts/e2e sets `UTTER_DATA_DIR`)? It runs next
/// to the installed Utter, so it skips the one-at-a-time rule and never touches the sign-in entry.
pub fn isolated() -> bool {
    std::env::var_os("UTTER_DATA_DIR").is_some_and(|d| !d.is_empty())
}

/// Is this the installed app (a release build, not a test copy)? Only it may register itself.
pub fn installed() -> bool {
    cfg!(not(debug_assertions)) && !isolated()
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
/// Utter's own key, for the user's choice (kept on uninstall, so upgrades keep it).
const UTTER_KEY: &str = r"Software\Utter";
const CHOICE: &str = "StartWithWindows";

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

impl StartupEntry for RunKey {
    fn exists(&self) -> anyhow::Result<bool> {
        match windows_registry::CURRENT_USER.open(RUN).and_then(|k| k.get_value(ENTRY_NAME)) {
            Ok(_) => Ok(true),
            Err(e) if not_found(&e) => Ok(false),
            Err(e) => Err(e.into()),
        }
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
    fn choice(&self) -> anyhow::Result<Option<bool>> {
        match windows_registry::CURRENT_USER.open(UTTER_KEY).and_then(|k| k.get_u32(CHOICE)) {
            Ok(v) => Ok(Some(v != 0)),
            Err(e) if not_found(&e) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    fn save_choice(&self, on: bool) -> anyhow::Result<()> {
        windows_registry::CURRENT_USER.create(UTTER_KEY)?.set_u32(CHOICE, on as u32)?;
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
        choice: Cell<Option<bool>>,
        exe: RefCell<String>,
        broken: bool,
    }

    impl Fake {
        fn at(exe: &str) -> Self {
            let f = Fake::default();
            *f.exe.borrow_mut() = exe.into();
            f
        }
        /// What the uninstaller does: the Run value goes, the choice stays.
        fn uninstall(&self) {
            *self.run.borrow_mut() = None;
            self.disabled_in_task_manager.set(false);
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
        fn choice(&self) -> anyhow::Result<Option<bool>> {
            Ok(self.choice.get())
        }
        fn save_choice(&self, on: bool) -> anyhow::Result<()> {
            self.choice.set(Some(on));
            Ok(())
        }
    }

    #[test]
    fn the_first_installed_run_turns_it_on() {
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
    fn an_upgrade_that_uninstalls_first_keeps_the_choice() {
        let on = Fake::at("C:/Utter/utter.exe");
        on_start(&on, true).unwrap();
        on.uninstall();
        on_start(&on, true).unwrap();
        assert!(is_on(&on).unwrap(), "on comes back after the reinstall");

        let off = Fake::at("C:/Utter/utter.exe");
        on_start(&off, true).unwrap();
        set(&off, false).unwrap();
        off.uninstall();
        on_start(&off, true).unwrap();
        assert!(!is_on(&off).unwrap(), "off stays off after the reinstall");
    }

    #[test]
    fn dev_builds_and_test_copies_never_register() {
        let f = Fake::at("C:/dev/target/debug/utter.exe");
        on_start(&f, false).unwrap();
        assert!(!f.exists().unwrap());
        assert_eq!(f.choice.get(), None, "they don't use up the first-run default");
    }

    #[test]
    fn a_failed_default_is_tried_again_next_run() {
        let broken = Fake { broken: true, ..Fake::at("x") };
        assert!(on_start(&broken, true).is_err());
        assert_eq!(broken.choice.get(), None);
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
