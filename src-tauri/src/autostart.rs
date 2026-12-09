//! Start with Windows. On by default: the first time a release build runs, Utter registers itself
//! to start at sign-in. After that the user's choice in Settings stands, even if they turned it off.

use crate::store::Store;

/// The command-line flag Windows passes when it starts Utter at sign-in.
pub const LOGIN_FLAG: &str = "--autostart";

/// Where "start at sign-in" is registered (the Windows Run key, via the autostart plugin).
pub trait Launcher {
    fn is_enabled(&self) -> anyhow::Result<bool>;
    fn enable(&self) -> anyhow::Result<()>;
    fn disable(&self) -> anyhow::Result<()>;
}

/// Turns Start with Windows on the first time Utter runs, then never again. Dev builds skip it,
/// so a debug exe in `target/` never gets registered.
pub fn apply_default(store: &Store, launcher: &dyn Launcher, release: bool) -> anyhow::Result<()> {
    if !release || store.autostart_default_applied()? {
        return Ok(());
    }
    if !launcher.is_enabled()? {
        launcher.enable()?;
    }
    store.set_autostart_default_applied()?;
    log::info!("autostart: on by default");
    Ok(())
}

/// Did Windows start Utter at sign-in (rather than the user opening it)?
pub fn launched_at_login(args: impl IntoIterator<Item = String>) -> bool {
    args.into_iter().any(|a| a == LOGIN_FLAG)
}

/// Whether Windows started this run at sign-in. Managed as app state.
pub struct LoginLaunch(pub bool);

/// The entry's name in the Run key. windows/hooks.nsh removes it on uninstall, so keep them equal.
pub const ENTRY_NAME: &str = "Utter";

/// The real launcher: this user's Run key (HKCU). Never the all-users key, even when Utter runs as
/// administrator, so it only ever affects the user who turned it on, and uninstall can remove it.
pub struct RunKey(auto_launch::AutoLaunch);

impl RunKey {
    /// Points the entry at the running exe.
    pub fn for_this_exe() -> anyhow::Result<Self> {
        let exe = std::env::current_exe()?;
        let launch = auto_launch::AutoLaunchBuilder::new()
            .set_app_name(ENTRY_NAME)
            .set_app_path(&exe.display().to_string())
            .set_args(&[LOGIN_FLAG])
            .set_windows_enable_mode(auto_launch::WindowsEnableMode::CurrentUser)
            .build()?;
        Ok(Self(launch))
    }
}

impl Launcher for RunKey {
    fn is_enabled(&self) -> anyhow::Result<bool> {
        Ok(self.0.is_enabled()?)
    }
    fn enable(&self) -> anyhow::Result<()> {
        Ok(self.0.enable()?)
    }
    fn disable(&self) -> anyhow::Result<()> {
        Ok(self.0.disable()?)
    }
}

/// Turns Start with Windows on or off and returns whether it's on now.
pub fn set(launcher: &dyn Launcher, on: bool) -> anyhow::Result<bool> {
    if on {
        launcher.enable()?;
    } else if launcher.is_enabled()? {
        launcher.disable()?;
    }
    let now = launcher.is_enabled()?;
    log::info!("autostart: {}", if now { "on" } else { "off" });
    Ok(now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[derive(Default)]
    struct FakeLauncher {
        on: Cell<bool>,
        enables: Cell<u32>,
        broken: bool,
    }

    impl Launcher for FakeLauncher {
        fn is_enabled(&self) -> anyhow::Result<bool> {
            if self.broken {
                anyhow::bail!("registry unavailable");
            }
            Ok(self.on.get())
        }
        fn enable(&self) -> anyhow::Result<()> {
            self.enables.set(self.enables.get() + 1);
            self.on.set(true);
            Ok(())
        }
        fn disable(&self) -> anyhow::Result<()> {
            self.on.set(false);
            Ok(())
        }
    }

    #[test]
    fn the_first_release_run_turns_it_on() {
        let store = Store::open_in_memory().unwrap();
        let l = FakeLauncher::default();
        apply_default(&store, &l, true).unwrap();
        assert!(l.on.get());
    }

    #[test]
    fn after_the_first_run_the_users_choice_stands() {
        let store = Store::open_in_memory().unwrap();
        let l = FakeLauncher::default();
        apply_default(&store, &l, true).unwrap();
        set(&l, false).unwrap();
        apply_default(&store, &l, true).unwrap();
        assert!(!l.on.get(), "turned off stays off");
        assert_eq!(l.enables.get(), 1);
    }

    #[test]
    fn dev_builds_never_register() {
        let store = Store::open_in_memory().unwrap();
        let l = FakeLauncher::default();
        apply_default(&store, &l, false).unwrap();
        assert!(!l.on.get());
        apply_default(&store, &l, true).unwrap();
        assert!(l.on.get(), "a dev run doesn't use up the first-run default");
    }

    #[test]
    fn a_failed_default_is_tried_again_next_run() {
        let store = Store::open_in_memory().unwrap();
        let broken = FakeLauncher { broken: true, ..Default::default() };
        assert!(apply_default(&store, &broken, true).is_err());
        let l = FakeLauncher::default();
        apply_default(&store, &l, true).unwrap();
        assert!(l.on.get());
    }

    #[test]
    fn set_reports_the_real_state() {
        let l = FakeLauncher::default();
        assert!(set(&l, true).unwrap());
        assert!(!set(&l, false).unwrap());
        assert!(!set(&l, false).unwrap(), "turning off twice is fine");
    }

    #[test]
    fn login_launch_is_told_apart_by_its_flag() {
        assert!(launched_at_login(["utter.exe".into(), "--autostart".into()]));
        assert!(!launched_at_login(["utter.exe".to_string()]));
    }
}
