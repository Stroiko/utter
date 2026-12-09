//! Global shortcuts: a WH_KEYBOARD_LL hook on its own thread.
//!
//! The hook only hides a key from other apps when it's the non-modifier key of one of Utter's
//! shortcuts (e.g. the Space of Ctrl + Win + Space), or while the user records a new shortcut, so
//! every other Windows shortcut keeps working. It feeds key events to [`ChordTracker`] and forwards
//! its outputs over a channel. The hook callback must return fast (Windows drops slow hooks), so it
//! only does bookkeeping.

mod chord;
pub mod shortcut;

pub use chord::{ChordOutput, ChordTracker, Key, KeyEvent};
pub use shortcut::{Combo, ShortcutId, Shortcuts};

use std::sync::mpsc::Sender;
use std::time::Instant;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL,
    VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, SetWindowsHookExW, TranslateMessage, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
    MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// Unassigned virtual-key code, used as the "mask" key (the same trick AutoHotkey uses).
const VK_MASK: u16 = 0xE8;

/// A shortcut event plus what the hook saw at that instant.
#[derive(Debug, Clone, Copy)]
pub struct HotkeyEvent {
    pub output: ChordOutput,
    pub at: Instant,
    /// Foreground HWND as an integer, captured inside the hook (0 if none).
    pub foreground: isize,
}

struct HookState {
    tracker: ChordTracker,
    tx: Sender<HotkeyEvent>,
    /// Where key reports go while the user records a new shortcut.
    capture_tx: Option<Sender<ChordOutput>>,
}

static STATE: OnceLock<Mutex<HookState>> = OnceLock::new();

/// Installs the hook on a dedicated thread, using `shortcuts`. Dictation and paste-last events are
/// sent on `tx`; `InjectMaskKey` is handled inside the hook and never sent.
pub fn spawn_hook(tx: Sender<HotkeyEvent>, shortcuts: Shortcuts) -> anyhow::Result<()> {
    STATE
        .set(Mutex::new(HookState { tracker: ChordTracker::new(shortcuts), tx, capture_tx: None }))
        .map_err(|_| anyhow::anyhow!("keyboard hook already installed"))?;

    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    std::thread::Builder::new().name("utter-hotkey".into()).spawn(move || unsafe {
        match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) {
            Ok(_) => {
                let _ = ready_tx.send(Ok(()));
            }
            Err(e) => {
                let _ = ready_tx.send(Err(e.to_string()));
                return;
            }
        }
        // Low-level hooks are called on the installing thread's message loop.
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    })?;
    ready_rx
        .recv()
        .map_err(|_| anyhow::anyhow!("hotkey thread died"))?
        .map_err(|e| anyhow::anyhow!("SetWindowsHookExW failed: {e}"))
}

fn with_state<T>(f: impl FnOnce(&mut HookState) -> T) -> Option<T> {
    STATE.get().and_then(|m| m.lock().ok()).map(|mut s| f(&mut s))
}

/// Uses changed shortcuts from the next key press. No-op if the hook isn't running.
pub fn set_shortcuts(shortcuts: Shortcuts) {
    with_state(|s| s.tracker.set_shortcuts(shortcuts));
}

/// Starts recording a new shortcut: every key is hidden from Windows and reported on `tx`
/// (`CaptureUpdate`, then `CaptureDone` or `CaptureCancelled`). Fails if the hook isn't running.
pub fn start_capture(tx: Sender<ChordOutput>) -> anyhow::Result<()> {
    with_state(|s| {
        s.tracker.start_capture();
        s.capture_tx = Some(tx);
    })
    .ok_or_else(|| anyhow::anyhow!("Shortcuts aren't running, so they can't be changed right now"))
}

pub fn cancel_capture() {
    with_state(|s| {
        s.tracker.cancel_capture();
        s.capture_tx = None;
    });
}

fn classify(vk: u32) -> Key {
    match vk {
        0x11 | 0xA2 | 0xA3 => Key::Ctrl,  // VK_CONTROL, VK_LCONTROL, VK_RCONTROL
        0x5B | 0x5C => Key::Win,          // VK_LWIN, VK_RWIN
        0x12 | 0xA4 | 0xA5 => Key::Alt,   // VK_MENU, VK_LMENU, VK_RMENU
        0x10 | 0xA0 | 0xA1 => Key::Shift, // VK_SHIFT, VK_LSHIFT, VK_RSHIFT
        other => Key::Other(other),
    }
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let mut swallow = false;
    if code >= 0 {
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let injected = (info.flags.0 & LLKHF_INJECTED.0) != 0;
        let msg = wparam.0 as u32;
        let ev = match msg {
            WM_KEYDOWN | WM_SYSKEYDOWN => Some(KeyEvent::Down(classify(info.vkCode))),
            WM_KEYUP | WM_SYSKEYUP => Some(KeyEvent::Up(classify(info.vkCode))),
            _ => None,
        };
        if let (false, Some(ev)) = (injected, ev) {
            with_state(|s| {
                // Physical state before this event; corrects key-ups the hook never saw.
                let mods = shortcut::Mods {
                    ctrl: is_down(&[VK_CONTROL]),
                    win: is_down(&[VK_LWIN, VK_RWIN]),
                    alt: is_down(&[VK_MENU]),
                    shift: is_down(&[VK_SHIFT]),
                };
                let mut outs = s.tracker.sync(mods, |vk| is_down(&[VIRTUAL_KEY(vk as u16)]));
                let reaction = s.tracker.feed(ev);
                swallow = reaction.swallow;
                outs.extend(reaction.outputs);
                for out in outs {
                    match out {
                        ChordOutput::InjectMaskKey => send_mask_key(),
                        ChordOutput::CaptureUpdate(_) | ChordOutput::CaptureDone(_) | ChordOutput::CaptureCancelled => {
                            let finished = !matches!(out, ChordOutput::CaptureUpdate(_));
                            if let Some(tx) = &s.capture_tx {
                                let _ = tx.send(out);
                            }
                            if finished {
                                s.capture_tx = None;
                            }
                        }
                        other => {
                            let foreground = unsafe { GetForegroundWindow() }.0 as isize;
                            let _ = s.tx.send(HotkeyEvent { output: other, at: Instant::now(), foreground });
                        }
                    }
                }
            });
        }
    }
    if swallow {
        return LRESULT(1);
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn is_down(keys: &[VIRTUAL_KEY]) -> bool {
    keys.iter().any(|vk| unsafe { GetAsyncKeyState(vk.0 as i32) } as u16 & 0x8000 != 0)
}

fn send_mask_key() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(VK_MASK), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    };
    let inputs = [key(Default::default()), key(KEYEVENTF_KEYUP)];
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}
