//! The focused text field, read through Windows UI Automation. Used only by the correction
//! watcher thread, only right after a paste, and never for password fields.

use std::time::Duration;

use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationValuePattern, UIA_TextPatternId,
    UIA_ValuePatternId,
};

use super::session::Field;

/// Fields longer than this are not read at all (big documents, logs).
pub const MAX_FIELD_CHARS: usize = 50_000;
/// Chromium-based apps build their accessibility tree on the first query, so the first focused
/// element can be a bare pane. Try a few times.
const CAPTURE_ATTEMPTS: usize = 3;
const CAPTURE_RETRY: Duration = Duration::from_millis(400);

/// Call once on the thread that uses UI Automation.
pub fn init_thread() -> bool {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() }
}

pub struct UiaField {
    element: IUIAutomationElement,
    password: bool,
}

impl UiaField {
    /// Wraps an element. A password flag that can't be read counts as a password (fails closed).
    fn new(element: IUIAutomationElement) -> Self {
        let password = unsafe { element.CurrentIsPassword() }.map(|b| b.as_bool()).unwrap_or(true);
        Self { element, password }
    }

    fn text_pattern(&self) -> Option<IUIAutomationTextPattern> {
        unsafe { self.element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok() }
    }

    fn value_pattern(&self) -> Option<IUIAutomationValuePattern> {
        unsafe { self.element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok() }
    }

    fn readable(&self) -> bool {
        self.text_pattern().is_some() || self.value_pattern().is_some()
    }
}

impl Field for UiaField {
    fn is_password(&self) -> bool {
        self.password
    }

    fn read(&mut self) -> Option<String> {
        if self.password {
            return None;
        }
        let text = unsafe {
            match self.text_pattern() {
                Some(tp) => tp.DocumentRange().and_then(|r| r.GetText((MAX_FIELD_CHARS + 1) as i32)).ok().map(|s| s.to_string()),
                None => self.value_pattern().and_then(|vp| vp.CurrentValue().ok()).map(|s| s.to_string()),
            }
        }?;
        // UI Automation counts UTF-16 units, so measure the same way.
        (text.encode_utf16().count() <= MAX_FIELD_CHARS).then_some(text)
    }
}

/// Why no field was captured (logged as a status; never any text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Miss {
    /// UI Automation itself couldn't start.
    NoAutomation,
    /// No element had focus.
    NoFocus,
    /// Focus is in a different process than the one Utter pasted into (pid of the focused one).
    OtherProcess(u32),
    /// The focused element doesn't expose its text.
    NotText,
}

/// The focused element, if it belongs to `target_pid` (the app Utter pasted into) and exposes its
/// text. Password fields are returned flagged so the session refuses them without reading.
pub fn capture_focused(target_pid: u32) -> Result<UiaField, Miss> {
    let uia: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.map_err(|_| Miss::NoAutomation)?;
    let mut miss = Miss::NoFocus;
    for attempt in 0..CAPTURE_ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(CAPTURE_RETRY);
        }
        let Ok(element) = (unsafe { uia.GetFocusedElement() }) else { continue };
        let Ok(pid) = (unsafe { element.CurrentProcessId() }) else { continue };
        let pid = pid as u32;
        if pid != target_pid {
            miss = Miss::OtherProcess(pid);
            continue;
        }
        let field = UiaField::new(element);
        if field.password || field.readable() {
            return Ok(field);
        }
        miss = Miss::NotText;
    }
    Err(miss)
}

#[cfg(test)]
mod tests {
    //! Runs the real UI Automation reader against a window this test owns. The window is shown
    //! off-screen without taking focus, and changed only by messages to its own handle: no
    //! keystrokes, no other app touched.

    use std::time::Instant;

    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, PostThreadMessageW, SendMessageW, TranslateMessage, ES_MULTILINE,
        ES_PASSWORD, MSG, WINDOW_STYLE, WM_QUIT, WM_SETTEXT, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
    };

    use super::*;
    use crate::corrections::{Correction, Session, Step, POLL_EVERY};

    /// UI Automation calls into windows of this same process fail when several run at once.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct TestEdit {
        _lock: std::sync::MutexGuard<'static, ()>,
        hwnd: isize,
        thread_id: u32,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl TestEdit {
        fn open(text: &str, password: bool) -> Self {
            let lock = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
            let text = text.to_string();
            let (tx, rx) = std::sync::mpsc::channel();
            let thread = std::thread::spawn(move || unsafe {
                let style = WS_POPUP | WS_VISIBLE | WINDOW_STYLE(if password { ES_PASSWORD as u32 } else { ES_MULTILINE as u32 });
                let hwnd = CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    w!("EDIT"),
                    &HSTRING::from(text),
                    style,
                    -4000,
                    -4000,
                    400,
                    100,
                    None,
                    None,
                    None,
                    None,
                )
                .expect("test window");
                tx.send((hwnd.0 as isize, GetCurrentThreadId())).unwrap();
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = DestroyWindow(hwnd);
            });
            let (hwnd, thread_id) = rx.recv().unwrap();
            Self { _lock: lock, hwnd, thread_id, thread: Some(thread) }
        }

        fn hwnd(&self) -> HWND {
            HWND(self.hwnd as *mut core::ffi::c_void)
        }

        fn set_text(&self, text: &str) {
            let text = HSTRING::from(text);
            unsafe { SendMessageW(self.hwnd(), WM_SETTEXT, Some(WPARAM(0)), Some(LPARAM(PCWSTR(text.as_ptr()).0 as isize))) };
        }

        fn field(&self) -> UiaField {
            assert!(init_thread());
            let uia: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.unwrap();
            UiaField::new(unsafe { uia.ElementFromHandle(self.hwnd()) }.unwrap())
        }
    }

    impl Drop for TestEdit {
        fn drop(&mut self) {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    const PASTED: &str = "On the reducibility build.";

    #[test]
    fn reads_an_edit_and_catches_a_word_fix() {
        let edit = TestEdit::open("Hi. On the reducibility build. Thanks.", false);
        let mut field = edit.field();
        assert!(!field.is_password());
        let f: &mut dyn Field = &mut field;
        let mut session = Session::start(f, PASTED, Instant::now(), &mut |d| std::thread::sleep(d)).expect("paste found");
        edit.set_text("Hi. On the Medusa build. Thanks.");
        let deadline = Instant::now() + POLL_EVERY * 10;
        let result = loop {
            assert!(Instant::now() < deadline, "watch never finished");
            std::thread::sleep(std::time::Duration::from_millis(100));
            let text = f.read();
            if let Step::Done(c) = session.observe(text.as_deref(), Instant::now()) {
                break c;
            }
        };
        assert_eq!(result, Some(Correction { from: "reducibility".into(), to: "Medusa".into() }));
    }

    #[test]
    fn a_different_document_is_never_watched() {
        // Notepad can open a file as a tab in another window, so focus may land on an unrelated
        // document. It won't contain the paste, so the watch never starts.
        let edit = TestEdit::open("Some other document entirely.", false);
        let mut field = edit.field();
        assert!(Session::start(&mut field, PASTED, Instant::now(), &mut |_| {}).is_none());
    }

    #[test]
    fn a_password_box_is_flagged_and_never_read() {
        let edit = TestEdit::open("hunter2", true);
        let mut field = edit.field();
        assert!(field.is_password());
        assert_eq!(field.read(), None);
        assert!(Session::start(&mut field, "hunter2", Instant::now(), &mut |_| {}).is_none());
    }
}
