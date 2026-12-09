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

use std::sync::atomic::{AtomicBool, Ordering};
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

/// What Utter's test scripts put in a key press's `dwExtraInfo` ("UTTR"), so the hook can tell
/// their key presses from every other program's, and from Utter's own mask key and paste keystroke.
pub const TEST_KEY_TAG: usize = 0x5554_5452;

/// Test mode: also react to key presses a test script sent (tagged with [`TEST_KEY_TAG`]). Kept
/// outside `STATE` so the hook can skip an injected event without touching the lock.
static ACCEPT_INJECTED: AtomicBool = AtomicBool::new(false);

/// Installs the hook on a dedicated thread, using `shortcuts`. Dictation and paste-last events are
/// sent on `tx`; `InjectMaskKey` is handled inside the hook and never sent.
///
/// `accept_injected`: also react to key presses sent by a test script (test mode only). Every
/// other injected event is always ignored.
pub fn spawn_hook(tx: Sender<HotkeyEvent>, shortcuts: Shortcuts, accept_injected: bool) -> anyhow::Result<()> {
    STATE
        .set(Mutex::new(HookState { tracker: ChordTracker::new(shortcuts), tx, capture_tx: None }))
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

/// Whether the hook should act on an event. Utter injects its own mask key and paste keystroke, so
/// injected events are skipped, except a test script's (`tagged`) when it is driving the app.
fn should_handle(injected: bool, tagged: bool, accept_injected: bool) -> bool {
    !injected || (accept_injected && tagged)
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
        if let Some(ev) = ev {
            let tagged = info.dwExtraInfo == TEST_KEY_TAG;
            // Decided before the lock: an injected event the hook skips (Utter's own mask key and
            // paste keystroke) never touches it.
            if should_handle(injected, tagged, ACCEPT_INJECTED.load(Ordering::Relaxed)) {
                if let Some(state) = STATE.get() {
                    // Physical state before this event; corrects key-ups the hook never saw.
                    let mods = shortcut::Mods {
                        ctrl: is_down(&[VK_CONTROL]),
                        win: is_down(&[VK_LWIN, VK_RWIN]),
                        alt: is_down(&[VK_MENU]),
                        shift: is_down(&[VK_SHIFT]),
                    };
                    // `on_key` releases the lock before it calls `send_mask_key`: SendInput
                    // re-enters this hook on this thread before it returns (see `on_key`).
                    swallow = on_key(state, ev, mods, |vk| is_down(&[VIRTUAL_KEY(vk as u16)]), send_mask_key);
                }
            }
        }
    }
    if swallow {
        return LRESULT(1);
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Feeds one handled key event to the tracker, sends the events it produces (dictation and
/// paste-last events on `tx`, recorded keys on `capture_tx`), then injects the mask key if the
/// chord asks for it. Returns whether the key should be hidden from other apps.
///
/// The order matters. SendInput, called on the thread that owns a low-level hook, runs the hook
/// again on this same thread before it returns: for the injected mask key, and possibly for
/// another key event that arrives meanwhile (in test mode, a test script's key press, which is handled).
/// A nested call that reaches the lock while this one still holds it never returns (std's
/// `Mutex` is not re-entrant), and the hotkey is dead until restart. So `inject_mask` only runs
/// once the guard is dropped. The other events are sent before that, under the lock, so they
/// reach their channels in the tracker's order even if a nested call sends its own in between.
fn on_key(
    state: &Mutex<HookState>,
    ev: KeyEvent,
    mods: shortcut::Mods,
    key_down: impl Fn(u32) -> bool,
    inject_mask: impl FnOnce(),
) -> bool {
    let (mask, swallow) = {
        let Ok(mut s) = state.lock() else { return false };
        let mut outs = s.tracker.sync(mods, key_down);
        let reaction = s.tracker.feed(ev);
        outs.extend(reaction.outputs);
        let mut mask = false;
        for out in outs {
            match out {
                ChordOutput::InjectMaskKey => mask = true,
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
        (mask, reaction.swallow)
    }; // The lock is released here, before any SendInput.
    if mask {
        inject_mask();
    }
    swallow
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
        for accept in [false, true] {
            assert!(should_handle(false, false, accept));
        }
    }

    #[test]
    fn a_test_scripts_keys_are_handled_only_in_test_mode() {
        assert!(should_handle(true, true, true));
        assert!(!should_handle(true, true, false));
    }

    #[test]
    fn other_injected_keys_are_always_ignored() {
        // Utter's own mask key and paste keystroke, and any other program's key presses.
        assert!(!should_handle(true, false, true));
        assert!(!should_handle(true, false, false));
    }

    fn hook_state() -> (Mutex<HookState>, Receiver<HotkeyEvent>) {
        let (tx, rx) = mpsc::channel();
        (Mutex::new(HookState { tracker: ChordTracker::new(Shortcuts::default()), tx, capture_tx: None }), rx)
    }

    fn mods(ctrl: bool, win: bool) -> shortcut::Mods {
        shortcut::Mods { ctrl, win, alt: false, shift: false }
    }

    fn no_keys(_: u32) -> bool {
        false
    }

    fn sent(rx: &Receiver<HotkeyEvent>) -> Vec<ChordOutput> {
        rx.try_iter().map(|e| e.output).collect()
    }

    #[test]
    fn mask_key_is_injected_after_ptt_down_with_the_lock_released() {
        let (state, rx) = hook_state();
        on_key(&state, Down(Key::Ctrl), mods(false, false), no_keys, || panic!("Ctrl alone asks for no mask key"));
        let mut injected = false;
        on_key(&state, Down(Key::Win), mods(true, false), no_keys, || {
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
            on_key(&state, Down(Key::Ctrl), mods(false, false), no_keys, || {});
            on_key(&state, Down(Key::Win), mods(true, false), no_keys, || {
                // A scripted Ctrl key-up reaching the hook while it is inside SendInput for the
                // mask key.
                on_key(&state, Up(Key::Ctrl), mods(true, win_down), no_keys, || panic!("a key-up asks for no mask key"));
            });
            assert_eq!(sent(&rx), vec![PttDown, PttUp], "win_down {win_down}");

            // The tracker agrees the chord is over: the next press starts a new one.
            on_key(&state, Up(Key::Win), mods(false, true), no_keys, || {});
            on_key(&state, Down(Key::Ctrl), mods(false, false), no_keys, || {});
            on_key(&state, Down(Key::Win), mods(true, false), no_keys, || {});
            assert_eq!(sent(&rx), vec![PttDown], "win_down {win_down}");
        }
    }

    #[test]
    fn recorded_keys_are_hidden_and_reported_on_the_capture_channel() {
        let (state, rx) = hook_state();
        let (cap_tx, cap_rx) = mpsc::channel();
        {
            let mut s = state.lock().unwrap();
            s.tracker.start_capture();
            s.capture_tx = Some(cap_tx);
        }
        assert!(on_key(&state, Down(Key::Ctrl), mods(false, false), no_keys, || {}));
        assert!(on_key(&state, Down(Key::Win), mods(true, false), no_keys, || {}));
        assert!(on_key(&state, Up(Key::Win), mods(true, true), no_keys, || {}));
        assert!(on_key(&state, Up(Key::Ctrl), mods(true, false), no_keys, || {}));
        let got: Vec<_> = cap_rx.try_iter().collect();
        assert!(matches!(got.last(), Some(ChordOutput::CaptureDone(c)) if c.ctrl && c.win && !c.alt), "{got:?}");
        assert!(state.lock().unwrap().capture_tx.is_none(), "capture channel dropped once done");
        assert_eq!(sent(&rx), vec![], "recording never starts a dictation");
    }
}
