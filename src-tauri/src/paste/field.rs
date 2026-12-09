//! Is there somewhere to paste? Before sending Ctrl+V, Utter asks UI Automation what has keyboard
//! focus in the target app. If it's clearly not a text box (a button, a file list, a web page with
//! nothing selected), the paste is skipped and the dictation is shown in a card to copy instead.
//!
//! The rules lean towards pasting: anything unclear (a game, a canvas app, an app that's still
//! building its accessibility tree) pastes as before.

use std::time::Duration;

use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation2, IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationValuePattern, UIA_TextPatternId,
    UIA_ValuePatternId,
};

use super::{is_terminal, Target};

/// What UI Automation says about the focused element (no text is ever read).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Focus {
    /// A UIA control type id, e.g. 50004 (Edit).
    pub control_type: i32,
    /// `Some(read_only)` when the element exposes a value; `None` when it doesn't.
    pub value_read_only: Option<bool>,
    pub text_pattern: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// A text box: paste.
    Text,
    /// Clearly not a text box: don't paste, show the card.
    NoText,
    /// Can't tell: paste, as Utter always has.
    Unknown,
}

const BUTTON: i32 = 50000;
const EDIT: i32 = 50004;
const DOCUMENT: i32 = 50030;
const PANE: i32 = 50033;

/// Controls that never take typed text: buttons, lists, menus, tabs, trees, static text, title bars.
const NOT_TEXT: &[i32] = &[
    BUTTON, 50001, 50002, 50003, 50005, 50006, 50007, 50008, 50009, 50010, 50011, 50012, 50013, 50014, 50015, 50016, 50017,
    50018, 50019, 50020, 50021, 50022, 50023, 50024, 50028, 50029, 50031, 50034, 50035, 50036, 50037, 50038,
];

pub fn classify(f: Focus) -> Verdict {
    let read_only = f.value_read_only == Some(true);
    match f.control_type {
        // A read-only box (or a Chromium page with nothing selected, which is a read-only document).
        EDIT | DOCUMENT if read_only => Verdict::NoText,
        EDIT | DOCUMENT => Verdict::Text,
        // Rich editors (contenteditable) are groups or custom controls exposing their text.
        _ if f.text_pattern && !read_only => Verdict::Text,
        // Explorer's file list says its value is editable (you can rename), but typing doesn't paste.
        t if NOT_TEXT.contains(&t) => Verdict::NoText,
        _ => Verdict::Unknown,
    }
}

/// Answers "is there a text box?" for a paste target.
pub trait FieldCheck: Send {
    fn check(&mut self, target: &Target) -> Verdict;
}

/// For tests and callers that always paste.
pub struct AlwaysPaste;
impl FieldCheck for AlwaysPaste {
    fn check(&mut self, _: &Target) -> Verdict {
        Verdict::Unknown
    }
}

/// Chromium apps answer with a bare pane while they build their accessibility tree.
const PANE_RETRIES: usize = 2;
const PANE_RETRY: Duration = Duration::from_millis(150);
/// A hung app mustn't hold up the paste.
const UIA_TIMEOUT_MS: u32 = 300;

/// The real check, through UI Automation. Call from a thread that has initialised COM.
pub struct UiaFieldCheck {
    uia: Option<IUIAutomation2>,
}

impl UiaFieldCheck {
    pub fn new() -> Self {
        let uia = unsafe { CoCreateInstance::<_, IUIAutomation2>(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| log::warn!("paste: UI Automation unavailable ({e}); pasting without a text box check"))
            .ok();
        if let Some(uia) = &uia {
            unsafe {
                let _ = uia.SetConnectionTimeout(UIA_TIMEOUT_MS);
                let _ = uia.SetTransactionTimeout(UIA_TIMEOUT_MS);
            }
        }
        Self { uia }
    }

    fn focus(&self, target_pid: Option<u32>) -> Option<Focus> {
        let uia = self.uia.as_ref()?;
        let e: IUIAutomationElement = unsafe { uia.GetFocusedElement() }.ok()?;
        // Focus in another app than the one being pasted into: not ours to judge.
        let pid = unsafe { e.CurrentProcessId() }.ok()? as u32;
        if target_pid.is_some_and(|t| t != pid) {
            return None;
        }
        let control_type = unsafe { e.CurrentControlType() }.ok()?.0;
        let value_read_only = unsafe { e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) }
            .ok()
            .and_then(|v| unsafe { v.CurrentIsReadOnly() }.ok())
            .map(|b| b.as_bool());
        let text_pattern = unsafe { e.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) }.is_ok();
        Some(Focus { control_type, value_read_only, text_pattern })
    }
}

// SAFETY: the UI Automation object is created in the multithreaded apartment (the dictation
// thread calls CoInitializeEx MTA first), where COM objects may be used from any thread. In practice
// it is created and used only on the dictation thread.
unsafe impl Send for UiaFieldCheck {}

impl Default for UiaFieldCheck {
    fn default() -> Self {
        Self::new()
    }
}

impl FieldCheck for UiaFieldCheck {
    fn check(&mut self, target: &Target) -> Verdict {
        // Terminals take a paste anywhere in the window.
        if target.process_name.as_deref().is_some_and(is_terminal) {
            return Verdict::Text;
        }
        let target_pid = crate::foreground::process_id_of(target.window);
        for attempt in 0..=PANE_RETRIES {
            if attempt > 0 {
                std::thread::sleep(PANE_RETRY);
            }
            let Some(focus) = self.focus(target_pid) else { return Verdict::Unknown };
            if focus.control_type == PANE && attempt < PANE_RETRIES {
                continue;
            }
            let verdict = classify(focus);
            log::info!("paste: focused control type {} -> {verdict:?}", focus.control_type);
            return verdict;
        }
        Verdict::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn focus(control_type: i32, value_read_only: Option<bool>, text_pattern: bool) -> Focus {
        Focus { control_type, value_read_only, text_pattern }
    }

    // Each case is what UI Automation reported on a real window (Chrome, Notepad, File Explorer).

    #[test]
    fn text_boxes_take_the_paste() {
        assert_eq!(classify(focus(EDIT, Some(false), true)), Verdict::Text, "Chrome textarea / input");
        assert_eq!(classify(focus(50026, None, true)), Verdict::Text, "Chrome contenteditable (a group)");
        assert_eq!(classify(focus(DOCUMENT, Some(false), true)), Verdict::Text, "Notepad");
        assert_eq!(classify(focus(DOCUMENT, None, true)), Verdict::Text, "a rich editor without a value");
        assert_eq!(classify(focus(EDIT, None, false)), Verdict::Text, "a plain edit with no patterns");
    }

    #[test]
    fn nowhere_to_type_shows_the_card() {
        assert_eq!(classify(focus(DOCUMENT, Some(true), true)), Verdict::NoText, "Chrome page with nothing selected");
        assert_eq!(classify(focus(BUTTON, None, false)), Verdict::NoText, "a button");
        assert_eq!(classify(focus(EDIT, Some(true), true)), Verdict::NoText, "a read-only input");
        assert_eq!(classify(focus(50007, Some(false), false)), Verdict::NoText, "Explorer file list (renamable, not typeable)");
        assert_eq!(classify(focus(50037, None, false)), Verdict::NoText, "a title bar");
    }

    #[test]
    fn unclear_cases_paste_as_before() {
        assert_eq!(classify(focus(PANE, None, false)), Verdict::Unknown, "a game window or a Chromium app still warming up");
        assert_eq!(classify(focus(50025, None, false)), Verdict::Unknown, "a custom control");
        assert_eq!(classify(focus(50032, None, false)), Verdict::Unknown, "a top-level window");
    }
}
