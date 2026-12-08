//! Paste text at the cursor: put it on the clipboard, send the paste keystroke, then restore
//! whatever the user had on the clipboard before.

mod combo;

pub use combo::{combo_for, PasteCombo};

use std::time::{Duration, Instant};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_INSERT, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};

pub trait Clipboard {
    /// `None` when the clipboard is empty or holds something other than text.
    fn get_text(&mut self) -> Option<String>;
    fn set_text(&mut self, s: &str) -> anyhow::Result<()>;
}

pub trait KeySender {
    fn send(&mut self, combo: PasteCombo);
}

pub trait Paster: Send {
    fn paste(&mut self, text: &str, process_name: Option<&str>) -> anyhow::Result<()>;
}

/// Clipboard-based paste. Restores the previous clipboard text after `restore_delay`, giving the
/// target app time to read the paste first. Non-text clipboard content is not restored.
pub struct ClipboardPaster<C: Clipboard, K: KeySender> {
    clipboard: C,
    keys: K,
    restore_delay: Duration,
}

impl<C: Clipboard, K: KeySender> ClipboardPaster<C, K> {
    pub fn new(clipboard: C, keys: K, restore_delay: Duration) -> Self {
        Self { clipboard, keys, restore_delay }
    }
}

impl<C: Clipboard + Send, K: KeySender + Send> Paster for ClipboardPaster<C, K> {
    fn paste(&mut self, text: &str, process_name: Option<&str>) -> anyhow::Result<()> {
        let previous = self.clipboard.get_text();
        self.clipboard.set_text(text)?;
        self.keys.send(process_name.map(combo_for).unwrap_or(PasteCombo::CtrlV));
        if let Some(prev) = previous {
            std::thread::sleep(self.restore_delay);
            self.clipboard.set_text(&prev)?;
        }
        Ok(())
    }
}

pub const DEFAULT_RESTORE_DELAY: Duration = Duration::from_millis(250);

/// The real Windows clipboard.
pub struct SystemClipboard(arboard::Clipboard);

impl SystemClipboard {
    pub fn new() -> anyhow::Result<Self> {
        Ok(Self(arboard::Clipboard::new()?))
    }
}

impl Clipboard for SystemClipboard {
    fn get_text(&mut self) -> Option<String> {
        self.0.get_text().ok()
    }
    fn set_text(&mut self, s: &str) -> anyhow::Result<()> {
        Ok(self.0.set_text(s)?)
    }
}

/// Sends the paste keystroke with SendInput.
pub struct WinKeySender;

impl KeySender for WinKeySender {
    fn send(&mut self, combo: PasteCombo) {
        // If the user still physically holds Win/Ctrl/Shift/Alt from the hotkey, our Ctrl+V would
        // become e.g. Win+V (clipboard history). Wait briefly for them to let go.
        wait_for_modifiers_released(Duration::from_millis(1000));
        let (modifier, key, key_flags) = match combo {
            PasteCombo::CtrlV => (VK_CONTROL, VIRTUAL_KEY(b'V' as u16), KEYBD_EVENT_FLAGS(0)),
            PasteCombo::ShiftInsert => (VK_SHIFT, VK_INSERT, KEYEVENTF_EXTENDEDKEY),
        };
        let inputs = [
            key_input(modifier, KEYBD_EVENT_FLAGS(0)),
            key_input(key, key_flags),
            key_input(key, key_flags | KEYEVENTF_KEYUP),
            key_input(modifier, KEYEVENTF_KEYUP),
        ];
        unsafe {
            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

fn key_input(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

fn wait_for_modifiers_released(timeout: Duration) {
    let start = Instant::now();
    let held = || {
        [VK_LWIN, VK_RWIN, VK_CONTROL, VK_SHIFT, VK_MENU]
            .iter()
            .any(|vk| unsafe { GetAsyncKeyState(vk.0 as i32) } as u16 & 0x8000 != 0)
    };
    while held() && start.elapsed() < timeout {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The production paster.
pub fn system_paster() -> anyhow::Result<ClipboardPaster<SystemClipboard, WinKeySender>> {
    Ok(ClipboardPaster::new(SystemClipboard::new()?, WinKeySender, DEFAULT_RESTORE_DELAY))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    type Log = Arc<Mutex<Vec<String>>>;

    struct FakeClipboard {
        log: Log,
        content: Option<String>,
    }
    impl Clipboard for FakeClipboard {
        fn get_text(&mut self) -> Option<String> {
            self.log.lock().unwrap().push("get".into());
            self.content.clone()
        }
        fn set_text(&mut self, s: &str) -> anyhow::Result<()> {
            self.log.lock().unwrap().push(format!("set({s})"));
            self.content = Some(s.to_string());
            Ok(())
        }
    }

    struct FakeKeys {
        log: Log,
    }
    impl KeySender for FakeKeys {
        fn send(&mut self, combo: PasteCombo) {
            self.log.lock().unwrap().push(format!("send({combo:?})"));
        }
    }

    fn paster(prev: Option<&str>) -> (ClipboardPaster<FakeClipboard, FakeKeys>, Log) {
        let log: Log = Default::default();
        let p = ClipboardPaster::new(
            FakeClipboard { log: log.clone(), content: prev.map(String::from) },
            FakeKeys { log: log.clone() },
            Duration::ZERO,
        );
        (p, log)
    }

    #[test]
    fn paste_sets_text_then_sends_combo_then_restores_previous() {
        let (mut p, log) = paster(Some("old"));
        p.paste("hello", Some("notepad.exe")).unwrap();
        assert_eq!(*log.lock().unwrap(), vec!["get", "set(hello)", "send(CtrlV)", "set(old)"]);
    }

    #[test]
    fn paste_does_not_restore_when_clipboard_was_empty() {
        let (mut p, log) = paster(None);
        p.paste("hello", Some("notepad.exe")).unwrap();
        assert_eq!(*log.lock().unwrap(), vec!["get", "set(hello)", "send(CtrlV)"]);
    }

    #[test]
    fn paste_into_vscode_uses_shift_insert() {
        let (mut p, log) = paster(None);
        p.paste("hello", Some("Code.exe")).unwrap();
        assert!(log.lock().unwrap().contains(&"send(ShiftInsert)".to_string()));
    }

    #[test]
    fn unknown_target_uses_ctrl_v() {
        let (mut p, log) = paster(None);
        p.paste("hello", None).unwrap();
        assert!(log.lock().unwrap().contains(&"send(CtrlV)".to_string()));
    }
}
