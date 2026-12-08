//! Global hotkey: a WH_KEYBOARD_LL hook on its own thread.
//!
//! The hook never swallows keys, so every other Windows shortcut keeps working. It feeds key
//! events to [`ChordTracker`] and forwards the push-to-talk outputs over a channel. The hook
//! callback must return fast (Windows drops slow hooks), so it only does bookkeeping.

mod chord;

pub use chord::{ChordOutput, ChordTracker, Key, KeyEvent};

use std::sync::mpsc::Sender;
use std::time::Instant;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL,
    VK_LWIN, VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, SetWindowsHookExW, TranslateMessage, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
    MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// Unassigned virtual-key code, used as the "mask" key (the same trick AutoHotkey uses).
const VK_MASK: u16 = 0xE8;

/// A push-to-talk event plus what the hook saw at that instant.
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
}

static STATE: OnceLock<Mutex<HookState>> = OnceLock::new();

/// Installs the hook on a dedicated thread. Push-to-talk events (`PttDown`, `PttUp`, `PttAbort`)
/// are sent on `tx`; `InjectMaskKey` is handled inside the hook and never sent.
pub fn spawn_hook(tx: Sender<HotkeyEvent>) -> anyhow::Result<()> {
    STATE
        .set(Mutex::new(HookState { tracker: ChordTracker::new(), tx }))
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

fn classify(vk: u32) -> Key {
    match vk {
        0x11 | 0xA2 | 0xA3 => Key::Ctrl, // VK_CONTROL, VK_LCONTROL, VK_RCONTROL
        0x5B | 0x5C => Key::Win,         // VK_LWIN, VK_RWIN
        other => Key::Other(other),
    }
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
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
            if let Some(state) = STATE.get() {
                if let Ok(mut s) = state.lock() {
                    // Physical state before this event; corrects key-ups the hook never saw.
                    let mut outs = s.tracker.sync(is_down(&[VK_CONTROL]), is_down(&[VK_LWIN, VK_RWIN]));
                    outs.extend(s.tracker.feed(ev));
                    for out in outs {
                        match out {
                            ChordOutput::InjectMaskKey => send_mask_key(),
                            other => {
                                let foreground = unsafe { GetForegroundWindow() }.0 as isize;
                                let _ = s.tx.send(HotkeyEvent { output: other, at: Instant::now(), foreground });
                            }
                        }
                    }
                }
            }
        }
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
