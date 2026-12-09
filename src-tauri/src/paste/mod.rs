//! Paste text at the cursor: put it on the clipboard, send the paste keystroke, then restore
//! whatever the user had on the clipboard before.
//!
//! If the paste may not have landed (focus moved, modifiers still held, input blocked), the
//! transcript is left on the clipboard instead, so the user can paste it by hand. If nothing that
//! takes text has focus, nothing is pasted and the clipboard isn't touched (see `field`).

mod combo;
pub mod field;

pub use combo::{combo_for, is_terminal, PasteCombo};

use std::borrow::Cow;
use std::time::{Duration, Instant};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_INSERT, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// Where the user was typing when they pressed the hotkey.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Target {
    pub process_name: Option<String>,
    /// Foreground HWND at key-down, as an integer. 0 = unknown (skip the focus check).
    pub window: isize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteOutcome {
    Pasted,
    /// The paste wasn't sent (or may not have landed); the transcript is on the clipboard.
    LeftOnClipboard,
    /// Nothing that takes text had focus, so no paste was sent and the clipboard is untouched.
    NoTextField,
}

/// What to paste: plain text, optionally with an HTML version of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payload {
    pub plain: String,
    pub html: Option<String>,
}

impl Payload {
    pub fn plain(text: impl Into<String>) -> Self {
        Self { plain: text.into(), html: None }
    }
}

pub trait Clipboard {
    /// `None` when the clipboard is empty or holds something other than text.
    fn get_text(&mut self) -> Option<String>;
    fn set_text(&mut self, s: &str) -> anyhow::Result<()>;
    /// Both formats at once: apps that take formatting read `html`, the rest read `plain`.
    fn set_html(&mut self, html: &str, plain: &str) -> anyhow::Result<()>;
    /// Puts back text the user had on the clipboard, exactly as it was read.
    fn restore_text(&mut self, s: &str) -> anyhow::Result<()> {
        self.set_text(s)
    }
}

pub trait KeySender {
    /// Waits for Win/Ctrl/Shift/Alt to be physically released. `false` if still held at timeout.
    fn wait_for_modifiers_released(&mut self) -> bool;
    fn foreground_window(&self) -> isize;
    /// `false` if Windows didn't accept all the input (e.g. blocked by an elevated window).
    fn send(&mut self, combo: PasteCombo) -> bool;
}

pub trait Paster: Send {
    fn paste(&mut self, payload: &Payload, target: &Target) -> anyhow::Result<PasteOutcome>;
}

/// Clipboard-based paste. Restores the previous clipboard text after `restore_delay`, giving the
/// target app time to read the paste first. Non-text clipboard content is not restored.
pub struct ClipboardPaster<C: Clipboard, K: KeySender> {
    clipboard: C,
    keys: K,
    restore_delay: Duration,
    field: Box<dyn field::FieldCheck>,
}

impl<C: Clipboard, K: KeySender> ClipboardPaster<C, K> {
    /// Pastes without checking for a text box.
    pub fn new(clipboard: C, keys: K, restore_delay: Duration) -> Self {
        Self { clipboard, keys, restore_delay, field: Box::new(field::AlwaysPaste) }
    }

    /// Checks for a text box before each paste.
    pub fn with_field_check(mut self, field: Box<dyn field::FieldCheck>) -> Self {
        self.field = field;
        self
    }
}

impl<C: Clipboard + Send, K: KeySender + Send> Paster for ClipboardPaster<C, K> {
    fn paste(&mut self, payload: &Payload, target: &Target) -> anyhow::Result<PasteOutcome> {
        if self.field.check(target) == field::Verdict::NoText {
            log::info!("no text box has focus; not pasting");
            return Ok(PasteOutcome::NoTextField);
        }
        log::debug!("step: text box checked");
        let previous = self.clipboard.get_text();
        log::debug!("step: clipboard read");
        match &payload.html {
            Some(html) => self.clipboard.set_html(html, &payload.plain)?,
            None => self.clipboard.set_text(&payload.plain)?,
        }
        log::debug!("step: clipboard set");

        // Holding Win while we send Ctrl+V would open clipboard history instead of pasting.
        if !self.keys.wait_for_modifiers_released() {
            log::warn!("hotkey modifiers still held; transcript left on clipboard");
            return Ok(PasteOutcome::LeftOnClipboard);
        }
        log::debug!("step: keys released");
        let front = self.keys.foreground_window();
        if target.window != 0 && front != target.window {
            // Names the program only (never a window title), so the log says what took focus.
            let taker = crate::foreground::process_name_of(front).unwrap_or_else(|| "unknown".into());
            log::warn!("focus moved to another window ({taker}); transcript left on clipboard");
            return Ok(PasteOutcome::LeftOnClipboard);
        }
        let combo = target.process_name.as_deref().map(combo_for).unwrap_or(PasteCombo::CtrlV);
        if !self.keys.send(combo) {
            log::warn!("paste keystroke was blocked; transcript left on clipboard");
            return Ok(PasteOutcome::LeftOnClipboard);
        }
        if let Some(prev) = previous {
            std::thread::sleep(self.restore_delay);
            self.clipboard.restore_text(&prev)?;
        }
        Ok(PasteOutcome::Pasted)
    }
}

pub const DEFAULT_RESTORE_DELAY: Duration = Duration::from_millis(250);
const MODIFIER_RELEASE_TIMEOUT: Duration = Duration::from_millis(1000);

/// The real Windows clipboard. Our writes are kept out of clipboard history (Win+V) and cloud
/// clipboard sync, so dictations don't pile up there. Plain text Utter pastes gets Windows line
/// breaks here, and only here: everything before the clipboard (history, the HTML) keeps `\n`.
/// The user's own text is deliberately put back raw (`restore_text`), exactly as it was read.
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
        use arboard::SetExtWindows;
        Ok(self.0.set().exclude_from_history().exclude_from_cloud().text(crlf(s))?)
    }
    fn set_html(&mut self, html: &str, plain: &str) -> anyhow::Result<()> {
        use arboard::SetExtWindows;
        Ok(self.0.set().exclude_from_history().exclude_from_cloud().html(Cow::Borrowed(html), Some(crlf(plain)))?)
    }
    fn restore_text(&mut self, s: &str) -> anyhow::Result<()> {
        use arboard::SetExtWindows;
        Ok(self.0.set().exclude_from_history().exclude_from_cloud().text(s)?)
    }
}

/// Windows line breaks for the real clipboard: classic Win32 edit boxes run bare-`\n` lines
/// together. Every `\n` not already preceded by `\r` becomes `\r\n`; text without line breaks is
/// passed through untouched.
fn crlf(text: &str) -> Cow<'_, str> {
    if !text.contains('\n') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + text.matches('\n').count());
    let mut prev = None;
    for c in text.chars() {
        if c == '\n' && prev != Some('\r') {
            out.push('\r');
        }
        out.push(c);
        prev = Some(c);
    }
    Cow::Owned(out)
}

/// Sends the paste keystroke with SendInput.
pub struct WinKeySender;

impl KeySender for WinKeySender {
    fn wait_for_modifiers_released(&mut self) -> bool {
        let start = Instant::now();
        let held = || {
            [VK_LWIN, VK_RWIN, VK_CONTROL, VK_SHIFT, VK_MENU]
                .iter()
                .any(|vk| unsafe { GetAsyncKeyState(vk.0 as i32) } as u16 & 0x8000 != 0)
        };
        while held() {
            if start.elapsed() >= MODIFIER_RELEASE_TIMEOUT {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }

    fn foreground_window(&self) -> isize {
        unsafe { GetForegroundWindow() }.0 as isize
    }

    fn send(&mut self, combo: PasteCombo) -> bool {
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
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        sent as usize == inputs.len()
    }
}

fn key_input(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

/// The production paster. Call on a thread that has initialised COM (for the text box check).
pub fn system_paster() -> anyhow::Result<ClipboardPaster<SystemClipboard, WinKeySender>> {
    Ok(ClipboardPaster::new(SystemClipboard::new()?, WinKeySender, DEFAULT_RESTORE_DELAY)
        .with_field_check(Box::new(field::UiaFieldCheck::new())))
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
        fn set_html(&mut self, html: &str, plain: &str) -> anyhow::Result<()> {
            self.log.lock().unwrap().push(format!("set_html({html}|{plain})"));
            self.content = Some(plain.to_string());
            Ok(())
        }
    }

    struct FakeKeys {
        log: Log,
        foreground: isize,
        modifiers_released: bool,
        send_ok: bool,
    }
    impl KeySender for FakeKeys {
        fn wait_for_modifiers_released(&mut self) -> bool {
            self.modifiers_released
        }
        fn foreground_window(&self) -> isize {
            self.foreground
        }
        fn send(&mut self, combo: PasteCombo) -> bool {
            self.log.lock().unwrap().push(format!("send({combo:?})"));
            self.send_ok
        }
    }

    const NOTEPAD: isize = 42;

    fn target(process: &str) -> Target {
        Target { process_name: Some(process.into()), window: NOTEPAD }
    }

    fn paster_with(prev: Option<&str>, keys: impl FnOnce(&mut FakeKeys)) -> (ClipboardPaster<FakeClipboard, FakeKeys>, Log) {
        let log: Log = Default::default();
        let mut k = FakeKeys { log: log.clone(), foreground: NOTEPAD, modifiers_released: true, send_ok: true };
        keys(&mut k);
        let p = ClipboardPaster::new(FakeClipboard { log: log.clone(), content: prev.map(String::from) }, k, Duration::ZERO);
        (p, log)
    }

    fn paster(prev: Option<&str>) -> (ClipboardPaster<FakeClipboard, FakeKeys>, Log) {
        paster_with(prev, |_| {})
    }

    #[test]
    fn paste_sets_text_then_sends_combo_then_restores_previous() {
        let (mut p, log) = paster(Some("old"));
        assert_eq!(p.paste(&Payload::plain("hello"), &target("notepad.exe")).unwrap(), PasteOutcome::Pasted);
        assert_eq!(*log.lock().unwrap(), vec!["get", "set(hello)", "send(CtrlV)", "set(old)"]);
    }

    #[test]
    fn paste_does_not_restore_when_clipboard_was_empty() {
        let (mut p, log) = paster(None);
        p.paste(&Payload::plain("hello"), &target("notepad.exe")).unwrap();
        assert_eq!(*log.lock().unwrap(), vec!["get", "set(hello)", "send(CtrlV)"]);
    }

    #[test]
    fn paste_into_vscode_uses_shift_insert() {
        let (mut p, log) = paster(None);
        p.paste(&Payload::plain("hello"), &target("Code.exe")).unwrap();
        assert!(log.lock().unwrap().contains(&"send(ShiftInsert)".to_string()));
    }

    #[test]
    fn unknown_target_uses_ctrl_v_without_focus_check() {
        let (mut p, log) = paster_with(None, |k| k.foreground = 7);
        let unknown = Target { process_name: None, window: 0 };
        assert_eq!(p.paste(&Payload::plain("hello"), &unknown).unwrap(), PasteOutcome::Pasted);
        assert!(log.lock().unwrap().contains(&"send(CtrlV)".to_string()));
    }

    #[test]
    fn focus_changed_leaves_transcript_on_clipboard_without_sending() {
        let (mut p, log) = paster_with(Some("old"), |k| k.foreground = 7);
        assert_eq!(p.paste(&Payload::plain("hello"), &target("notepad.exe")).unwrap(), PasteOutcome::LeftOnClipboard);
        assert_eq!(*log.lock().unwrap(), vec!["get", "set(hello)"]);
    }

    #[test]
    fn modifiers_still_held_leaves_transcript_on_clipboard() {
        let (mut p, log) = paster_with(Some("old"), |k| k.modifiers_released = false);
        assert_eq!(p.paste(&Payload::plain("hello"), &target("notepad.exe")).unwrap(), PasteOutcome::LeftOnClipboard);
        assert_eq!(*log.lock().unwrap(), vec!["get", "set(hello)"]);
    }

    #[test]
    fn blocked_sendinput_does_not_restore_over_transcript() {
        let (mut p, log) = paster_with(Some("old"), |k| k.send_ok = false);
        assert_eq!(p.paste(&Payload::plain("hello"), &target("notepad.exe")).unwrap(), PasteOutcome::LeftOnClipboard);
        assert_eq!(*log.lock().unwrap(), vec!["get", "set(hello)", "send(CtrlV)"]);
    }

    #[test]
    fn formatted_payload_sets_html_with_plain_alternative() {
        let (mut p, log) = paster(None);
        let payload = Payload { plain: "x".into(), html: Some("<b>x</b>".into()) };
        assert_eq!(p.paste(&payload, &target("notepad.exe")).unwrap(), PasteOutcome::Pasted);
        let log = log.lock().unwrap();
        assert!(log.contains(&"set_html(<b>x</b>|x)".to_string()));
        assert!(!log.contains(&"set(x)".to_string()));
    }

    #[test]
    fn plain_payload_pastes_as_before() {
        let (mut p, log) = paster(Some("old"));
        assert_eq!(p.paste(&Payload::plain("hello"), &target("notepad.exe")).unwrap(), PasteOutcome::Pasted);
        assert_eq!(*log.lock().unwrap(), vec!["get", "set(hello)", "send(CtrlV)", "set(old)"]);
    }

    /// Logs which method wrote what, so a test can tell the paste from the restore.
    struct SpyClipboard {
        log: Log,
        content: Option<String>,
    }
    impl Clipboard for SpyClipboard {
        fn get_text(&mut self) -> Option<String> {
            self.content.clone()
        }
        fn set_text(&mut self, s: &str) -> anyhow::Result<()> {
            self.log.lock().unwrap().push(format!("set_text({s:?})"));
            Ok(())
        }
        fn set_html(&mut self, html: &str, plain: &str) -> anyhow::Result<()> {
            self.log.lock().unwrap().push(format!("set_html({html:?}, {plain:?})"));
            Ok(())
        }
        fn restore_text(&mut self, s: &str) -> anyhow::Result<()> {
            self.log.lock().unwrap().push(format!("restore_text({s:?})"));
            Ok(())
        }
    }

    struct Fixed(field::Verdict);
    impl field::FieldCheck for Fixed {
        fn check(&mut self, _: &Target) -> field::Verdict {
            self.0
        }
    }

    #[test]
    fn previous_text_is_put_back_through_restore_text() {
        let log: Log = Default::default();
        let keys = FakeKeys { log: log.clone(), foreground: NOTEPAD, modifiers_released: true, send_ok: true };
        let clipboard = SpyClipboard { log: log.clone(), content: Some("copied\nfrom an LF file".into()) };
        let mut p = ClipboardPaster::new(clipboard, keys, Duration::ZERO);
        assert_eq!(p.paste(&Payload::plain("hello"), &target("notepad.exe")).unwrap(), PasteOutcome::Pasted);
        assert_eq!(
            *log.lock().unwrap(),
            vec![r#"set_text("hello")"#, "send(CtrlV)", r#"restore_text("copied\nfrom an LF file")"#]
        );
    }

    #[test]
    fn crlf_turns_bare_line_breaks_into_windows_ones() {
        assert_eq!(crlf("a\nb"), "a\r\nb");
        assert_eq!(crlf("a\n\nb\n"), "a\r\n\r\nb\r\n");
        assert_eq!(crlf("a\r\nb\nc"), "a\r\nb\r\nc");
    }

    #[test]
    fn crlf_leaves_windows_line_breaks_and_single_lines_alone() {
        assert_eq!(crlf("a\r\nb"), "a\r\nb");
        assert!(matches!(crlf("one line, no breaks"), Cow::Borrowed("one line, no breaks")));
    }

    #[test]
    fn formatted_payload_restores_previous_text() {
        let (mut p, log) = paster(Some("old"));
        let payload = Payload { plain: "x".into(), html: Some("<b>x</b>".into()) };
        p.paste(&payload, &target("notepad.exe")).unwrap();
        assert_eq!(log.lock().unwrap().last().unwrap(), "set(old)");
    }

    #[test]
    fn no_text_box_sends_nothing_and_leaves_the_clipboard_alone() {
        let (p, log) = paster(Some("old"));
        let mut p = p.with_field_check(Box::new(Fixed(field::Verdict::NoText)));
        assert_eq!(p.paste(&Payload::plain("hello"), &target("explorer.exe")).unwrap(), PasteOutcome::NoTextField);
        assert!(log.lock().unwrap().is_empty(), "clipboard never read or written, no keystroke");
    }

    #[test]
    fn text_box_or_unclear_pastes_as_before() {
        for v in [field::Verdict::Text, field::Verdict::Unknown] {
            let (p, log) = paster(Some("old"));
            let mut p = p.with_field_check(Box::new(Fixed(v)));
            assert_eq!(p.paste(&Payload::plain("hello"), &target("notepad.exe")).unwrap(), PasteOutcome::Pasted);
            assert_eq!(*log.lock().unwrap(), vec!["get", "set(hello)", "send(CtrlV)", "set(old)"]);
        }
    }
}
