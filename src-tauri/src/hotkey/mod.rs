//! Global hotkey: a WH_KEYBOARD_LL hook on its own thread.
//!
//! The hook never swallows keys, so every other Windows shortcut keeps working. It feeds key
//! events to [`ChordTracker`] and forwards the push-to-talk outputs over a channel. The hook
//! callback must return fast (Windows drops slow hooks), so it only does bookkeeping.

mod chord;

pub use chord::{ChordOutput, ChordTracker, Key, KeyEvent};

use std::sync::atomic::{AtomicBool, Ordering};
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

/// Test mode: also react to Ctrl/Win events sent by another program. Kept outside `STATE` so the
/// hook can skip an injected event without touching the lock.
static ACCEPT_INJECTED: AtomicBool = AtomicBool::new(false);

/// Installs the hook on a dedicated thread. Push-to-talk events (`PttDown`, `PttUp`, `PttAbort`)
/// are sent on `tx`; `InjectMaskKey` is handled inside the hook and never sent.
///
/// `accept_injected`: also react to Ctrl/Win events sent by another program (test mode only).
/// Injected events for any other key are always ignored.
pub fn spawn_hook(tx: Sender<HotkeyEvent>, accept_injected: bool) -> anyhow::Result<()> {
    STATE
        .set(Mutex::new(HookState { tracker: ChordTracker::new(), tx }))
        .map_err(|_| anyhow::anyhow!("keyboard hook already installed"))?;
    ACCEPT_INJECTED.store(accept_injected, Ordering::Relaxed);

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

/// Whether the hook should act on an event. Utter injects its own mask key and paste keystroke, so
/// injected events are skipped, except Ctrl/Win when a test script is driving the app.
fn should_handle(injected: bool, key: Key, accept_injected: bool) -> bool {
    !injected || (accept_injected && matches!(key, Key::Ctrl | Key::Win))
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
        if let Some(ev) = ev {
            let key = match ev {
                KeyEvent::Down(k) | KeyEvent::Up(k) => k,
            };
            // Decided before the lock: an injected event the hook skips (Utter's own mask key and
            // paste keystroke) never touches it.
            if should_handle(injected, key, ACCEPT_INJECTED.load(Ordering::Relaxed)) {
                if let Some(state) = STATE.get() {
                    // Physical state before this event; corrects key-ups the hook never saw.
                    let (ctrl_down, win_down) = (is_down(&[VK_CONTROL]), is_down(&[VK_LWIN, VK_RWIN]));
                    // `on_key` releases the lock before it calls `send_mask_key`: SendInput
                    // re-enters this hook on this thread before it returns (see `on_key`).
                    on_key(state, ev, ctrl_down, win_down, send_mask_key);
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Feeds one handled key event to the tracker, sends the push-to-talk events it produces, then
/// injects the mask key if the chord asks for it.
///
/// The order matters. SendInput, called on the thread that owns a low-level hook, runs the hook
/// again on this same thread before it returns: for the injected mask key, and possibly for
/// another key event that arrives meanwhile (in test mode, a scripted Ctrl/Win, which is handled).
/// A nested call that reaches the lock while this one still holds it never returns (std's
/// `Mutex` is not re-entrant), and the hotkey is dead until restart. So `inject_mask` only runs
/// once the guard is dropped. The push-to-talk events are sent before that, under the lock, so
/// they reach the channel in the tracker's order even if a nested call sends its own in between.
fn on_key(state: &Mutex<HookState>, ev: KeyEvent, ctrl_down: bool, win_down: bool, inject_mask: impl FnOnce()) {
    let mask = {
        let Ok(mut s) = state.lock() else { return };
        let mut outs = s.tracker.sync(ctrl_down, win_down);
        outs.extend(s.tracker.feed(ev));
        let mut mask = false;
        for out in outs {
            match out {
                ChordOutput::InjectMaskKey => mask = true,
                other => {
                    let foreground = unsafe { GetForegroundWindow() }.0 as isize;
                    let _ = s.tx.send(HotkeyEvent { output: other, at: Instant::now(), foreground });
                }
            }
        }
        mask
    }; // The lock is released here, before any SendInput.
    if mask {
        inject_mask();
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{self, Receiver};
    use ChordOutput::{PttDown, PttUp};
    use KeyEvent::{Down, Up};

    #[test]
    fn physical_keys_are_always_handled() {
        for key in [Key::Ctrl, Key::Win, Key::Other(0x41)] {
            assert!(should_handle(false, key, false));
            assert!(should_handle(false, key, true));
        }
    }

    #[test]
    fn injected_ctrl_and_win_are_handled_only_in_test_mode() {
        for key in [Key::Ctrl, Key::Win] {
            assert!(should_handle(true, key, true));
            assert!(!should_handle(true, key, false));
        }
    }

    #[test]
    fn injected_other_keys_are_always_ignored() {
        assert!(!should_handle(true, Key::Other(0xE8), true));
        assert!(!should_handle(true, Key::Other(0x56), false));
    }

    fn hook_state() -> (Mutex<HookState>, Receiver<HotkeyEvent>) {
        let (tx, rx) = mpsc::channel();
        (Mutex::new(HookState { tracker: ChordTracker::new(), tx }), rx)
    }

    fn sent(rx: &Receiver<HotkeyEvent>) -> Vec<ChordOutput> {
        rx.try_iter().map(|e| e.output).collect()
    }

    #[test]
    fn mask_key_is_injected_after_ptt_down_with_the_lock_released() {
        let (state, rx) = hook_state();
        on_key(&state, Down(Key::Ctrl), false, false, || panic!("Ctrl alone asks for no mask key"));
        let mut injected = false;
        on_key(&state, Down(Key::Win), true, false, || {
            // SendInput runs the hook again on this thread right here, so the lock must be free.
            assert!(state.try_lock().is_ok(), "the lock is still held while the mask key is injected");
            assert_eq!(sent(&rx), vec![PttDown], "PttDown must already be on the channel");
            injected = true;
        });
        assert!(injected);
    }

    #[test]
    fn key_up_handled_during_the_injection_comes_after_ptt_down() {
        // Win's key-down is still being handled, so Windows may or may not report Win as down yet.
        for win_down in [false, true] {
            let (state, rx) = hook_state();
            on_key(&state, Down(Key::Ctrl), false, false, || {});
            on_key(&state, Down(Key::Win), true, false, || {
                // A scripted Ctrl key-up reaching the hook while it is inside SendInput for the
                // mask key.
                on_key(&state, Up(Key::Ctrl), true, win_down, || panic!("a key-up asks for no mask key"));
            });
            assert_eq!(sent(&rx), vec![PttDown, PttUp], "win_down {win_down}");

            // The tracker agrees the chord is over: the next press starts a new one.
            on_key(&state, Up(Key::Win), false, true, || {});
            on_key(&state, Down(Key::Ctrl), false, false, || {});
            on_key(&state, Down(Key::Win), true, false, || {});
            assert_eq!(sent(&rx), vec![PttDown], "win_down {win_down}");
        }
    }
}
