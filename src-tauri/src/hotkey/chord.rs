//! Pure logic for the shortcuts. Fed raw key events by the low-level hook; decides when dictation
//! starts and stops, when to paste the last transcript, which keys to hide from other apps, and when
//! to inject a mask key so releasing Win or Alt doesn't open Start or a menu bar.
//!
//! - Push to talk: hold the keys; let go to finish. Any other key cancels (e.g. Ctrl+Win+Left).
//! - Hands-free: press to start, press again (or push to talk) to finish, Esc to cancel. While
//!   holding push to talk, tapping the extra hands-free key (Space by default) locks it on.
//! - Paste last transcript: press once.
//! - Capture: while the Shortcuts dialog records a new shortcut, every key is hidden from Windows
//!   and other apps, and reported instead.

use std::collections::BTreeSet;

use super::shortcut::{Combo, Mods, Shortcuts, VK_ESCAPE};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Ctrl,
    Win,
    Alt,
    Shift,
    /// Any other key, by Windows virtual-key code.
    Other(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEvent {
    Down(Key),
    Up(Key),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChordOutput {
    /// Start recording (push to talk or hands-free).
    PttDown,
    /// Finish: transcribe and paste.
    PttUp,
    /// Drop the recording.
    PttAbort,
    /// Push to talk became hands-free; keep recording.
    LockHandsFree,
    PasteLast,
    /// Send a harmless key now, while Win/Alt is still held, so releasing it doesn't open Start or a
    /// menu bar. (Injected input is queued after the current event, so injecting at key-up would be
    /// too late.)
    InjectMaskKey,
    /// The keys held so far while recording a new shortcut.
    CaptureUpdate(Combo),
    /// All keys were let go: this is the new shortcut.
    CaptureDone(Combo),
    /// Esc was pressed before any other key.
    CaptureCancelled,
}

/// What to do with one key event.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reaction {
    pub outputs: Vec<ChordOutput>,
    /// Hide this key event from other apps (a shortcut's non-modifier key, or anything during capture).
    pub swallow: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Idle,
    /// Push to talk is held.
    Holding,
    HandsFree,
    /// A shortcut finished or was cancelled; nothing starts until every key is let go.
    WaitRelease,
}

#[derive(Debug)]
pub struct ChordTracker {
    shortcuts: Shortcuts,
    mods: Mods,
    /// Non-modifier keys held.
    others: BTreeSet<u32>,
    mode: Mode,
    /// Keys whose down was hidden, so their up is hidden too.
    swallowed: BTreeSet<KeyId>,
    /// Recording a new shortcut: the biggest combo held so far.
    capture: Option<Combo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum KeyId {
    Ctrl,
    Win,
    Alt,
    Shift,
    Other(u32),
}

impl From<Key> for KeyId {
    fn from(k: Key) -> Self {
        match k {
            Key::Ctrl => KeyId::Ctrl,
            Key::Win => KeyId::Win,
            Key::Alt => KeyId::Alt,
            Key::Shift => KeyId::Shift,
            Key::Other(v) => KeyId::Other(v),
        }
    }
}

impl Default for ChordTracker {
    fn default() -> Self {
        Self::new(Shortcuts::default())
    }
}

impl ChordTracker {
    pub fn new(shortcuts: Shortcuts) -> Self {
        Self { shortcuts, mods: Mods::default(), others: BTreeSet::new(), mode: Mode::Idle, swallowed: BTreeSet::new(), capture: None }
    }

    pub fn set_shortcuts(&mut self, shortcuts: Shortcuts) {
        self.shortcuts = shortcuts;
    }

    pub fn start_capture(&mut self) {
        self.capture = Some(Combo::default());
    }

    pub fn cancel_capture(&mut self) {
        self.capture = None;
    }

    pub fn capturing(&self) -> bool {
        self.capture.is_some()
    }

    fn held(&self, k: Key) -> bool {
        match k {
            Key::Ctrl => self.mods.ctrl,
            Key::Win => self.mods.win,
            Key::Alt => self.mods.alt,
            Key::Shift => self.mods.shift,
            Key::Other(v) => self.others.contains(&v),
        }
    }

    fn set_held(&mut self, k: Key, down: bool) {
        match k {
            Key::Ctrl => self.mods.ctrl = down,
            Key::Win => self.mods.win = down,
            Key::Alt => self.mods.alt = down,
            Key::Shift => self.mods.shift = down,
            Key::Other(v) => {
                if down {
                    self.others.insert(v);
                } else {
                    self.others.remove(&v);
                }
            }
        }
    }

    fn nothing_held(&self) -> bool {
        !self.mods.any() && self.others.is_empty()
    }

    /// Exactly `combo`'s keys are held, and `k` (just pressed) is one of them.
    fn completes(&self, combo: &Combo, k: Key) -> bool {
        if combo.is_empty() || self.mods != combo.mods() {
            return false;
        }
        match (combo.key, k) {
            (None, Key::Other(_)) => false,
            (None, _) => self.others.is_empty(),
            (Some(want), Key::Other(v)) => want == v && self.others.len() == 1,
            (Some(_), _) => false,
        }
    }

    fn in_combo(combo: &Combo, k: Key) -> bool {
        match k {
            Key::Ctrl => combo.ctrl,
            Key::Win => combo.win,
            Key::Alt => combo.alt,
            Key::Shift => combo.shift,
            Key::Other(v) => combo.key == Some(v),
        }
    }

    /// Corrects the tracked keys from the physical key state. Low-level hooks miss key-ups on the
    /// secure desktop (Ctrl+Alt+Del, UAC) and in elevated windows; without this a stuck key would
    /// start the mic on the next tap of another, or block push to talk.
    pub fn sync(&mut self, mods: Mods, is_down: impl Fn(u32) -> bool) -> Vec<ChordOutput> {
        let mut out = Vec::new();
        // Windows never marks a key the hook hid as down, so those keep what the hook saw; their
        // key-ups still reach the hook.
        let hid = |k: KeyId| self.swallowed.contains(&k);
        self.mods = Mods {
            ctrl: mods.ctrl || (self.mods.ctrl && hid(KeyId::Ctrl)),
            win: mods.win || (self.mods.win && hid(KeyId::Win)),
            alt: mods.alt || (self.mods.alt && hid(KeyId::Alt)),
            shift: mods.shift || (self.mods.shift && hid(KeyId::Shift)),
        };
        let swallowed = &self.swallowed;
        self.others.retain(|v| is_down(*v) || swallowed.contains(&KeyId::Other(*v)));
        if self.mode == Mode::Holding {
            let ptt = self.shortcuts.push_to_talk;
            let held = ptt.mods().ctrl <= mods.ctrl
                && ptt.mods().win <= mods.win
                && ptt.mods().alt <= mods.alt
                && ptt.mods().shift <= mods.shift
                && ptt.key.is_none_or(|k| self.others.contains(&k));
            if !held {
                out.push(ChordOutput::PttUp);
                self.mode = Mode::WaitRelease;
            }
        }
        if self.mode == Mode::WaitRelease && self.nothing_held() {
            self.mode = Mode::Idle;
        }
        out
    }

    pub fn feed(&mut self, ev: KeyEvent) -> Reaction {
        match ev {
            KeyEvent::Down(k) => self.down(k),
            KeyEvent::Up(k) => self.up(k),
        }
    }

    fn down(&mut self, k: Key) -> Reaction {
        // Auto-repeat: a key that's already down does nothing new.
        if self.held(k) {
            return Reaction { outputs: vec![], swallow: self.swallowed.contains(&k.into()) };
        }
        self.set_held(k, true);
        if self.capture.is_some() {
            return self.capture_down(k);
        }
        let mut r = Reaction::default();
        let mask = |c: &Combo| if c.needs_mask() { Some(ChordOutput::InjectMaskKey) } else { None };
        let s = self.shortcuts;
        match self.mode {
            Mode::Idle => {
                if self.completes(&s.paste_last, k) {
                    r.outputs.extend(mask(&s.paste_last));
                    r.outputs.push(ChordOutput::PasteLast);
                    self.mode = Mode::WaitRelease;
                } else if self.completes(&s.hands_free, k) {
                    r.outputs.extend(mask(&s.hands_free));
                    r.outputs.push(ChordOutput::PttDown);
                    self.mode = Mode::HandsFree;
                } else if self.completes(&s.push_to_talk, k) {
                    r.outputs.extend(mask(&s.push_to_talk));
                    r.outputs.push(ChordOutput::PttDown);
                    self.mode = Mode::Holding;
                } else {
                    return r;
                }
            }
            Mode::Holding => {
                if self.completes(&s.hands_free, k) {
                    r.outputs.push(ChordOutput::LockHandsFree);
                    self.mode = Mode::HandsFree;
                } else if !Self::in_combo(&s.push_to_talk, k) {
                    r.outputs.push(ChordOutput::PttAbort);
                    self.mode = Mode::WaitRelease;
                    return r;
                } else {
                    return r;
                }
            }
            Mode::HandsFree => {
                if k == Key::Other(VK_ESCAPE) {
                    r.outputs.push(ChordOutput::PttAbort);
                    self.mode = Mode::WaitRelease;
                } else if self.completes(&s.hands_free, k) || self.completes(&s.push_to_talk, k) {
                    r.outputs.extend(mask(&Combo { ctrl: self.mods.ctrl, win: self.mods.win, alt: self.mods.alt, shift: self.mods.shift, key: None }));
                    r.outputs.push(ChordOutput::PttUp);
                    self.mode = Mode::WaitRelease;
                } else {
                    return r;
                }
            }
            Mode::WaitRelease => {
                // A shortcut already fired on an earlier key of this press (Ctrl+Win stops
                // hands-free before the Space of Ctrl+Win+Space lands). The rest of that shortcut
                // is still hidden from the app, or Windows would act on Win+Space.
                let rest = matches!(k, Key::Other(_)) && [s.push_to_talk, s.hands_free, s.paste_last].iter().any(|c| self.completes(c, k));
                if !rest {
                    return r;
                }
            }
        }
        // The key that set off a shortcut is hidden from the app (modifiers never are).
        if matches!(k, Key::Other(_)) {
            r.swallow = true;
            self.swallowed.insert(k.into());
        }
        r
    }

    fn up(&mut self, k: Key) -> Reaction {
        self.set_held(k, false);
        let swallow = self.swallowed.remove(&k.into());
        let mut r = Reaction { outputs: vec![], swallow };
        if let Some(combo) = self.capture {
            if self.nothing_held() && !combo.is_empty() {
                self.capture = None;
                r.outputs.push(ChordOutput::CaptureDone(combo));
            }
            return r;
        }
        if self.mode == Mode::Holding && Self::in_combo(&self.shortcuts.push_to_talk, k) {
            r.outputs.push(ChordOutput::PttUp);
            self.mode = Mode::WaitRelease;
        }
        if self.mode == Mode::WaitRelease && self.nothing_held() {
            self.mode = Mode::Idle;
        }
        r
    }

    fn capture_down(&mut self, k: Key) -> Reaction {
        let mut combo = self.capture.unwrap_or_default();
        self.swallowed.insert(k.into());
        if k == Key::Other(VK_ESCAPE) && combo.is_empty() {
            self.capture = None;
            return Reaction { outputs: vec![ChordOutput::CaptureCancelled], swallow: true };
        }
        match k {
            Key::Ctrl => combo.ctrl = true,
            Key::Win => combo.win = true,
            Key::Alt => combo.alt = true,
            Key::Shift => combo.shift = true,
            // One non-modifier key: the latest one pressed.
            Key::Other(v) => combo.key = Some(v),
        }
        self.capture = Some(combo);
        Reaction { outputs: vec![ChordOutput::CaptureUpdate(combo)], swallow: true }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotkey::shortcut::ShortcutId;
    use ChordOutput::*;
    use Key::*;
    use KeyEvent::*;

    const LEFT_ARROW: u32 = 0x25;
    const SPACE: u32 = 0x20;
    const Z: u32 = 0x5A;
    const ESC: u32 = 0x1B;
    const F8: u32 = 0x77;

    fn outs(t: &mut ChordTracker, evs: &[KeyEvent]) -> Vec<ChordOutput> {
        evs.iter().flat_map(|e| t.feed(*e).outputs).collect()
    }

    fn t() -> ChordTracker {
        ChordTracker::default()
    }

    fn no_mods() -> Mods {
        Mods::default()
    }

    // ---- Push to talk (Ctrl + Win), as before ----

    #[test]
    fn ctrl_then_win_starts_ptt() {
        let mut t = t();
        assert_eq!(outs(&mut t, &[Down(Ctrl)]), vec![]);
        assert_eq!(outs(&mut t, &[Down(Win)]), vec![InjectMaskKey, PttDown]);
    }

    #[test]
    fn win_then_ctrl_starts_ptt() {
        let mut t = t();
        assert_eq!(outs(&mut t, &[Down(Win), Down(Ctrl)]), vec![InjectMaskKey, PttDown]);
    }

    #[test]
    fn releasing_either_key_ends_ptt_once() {
        let mut t = t();
        outs(&mut t, &[Down(Ctrl), Down(Win)]);
        assert_eq!(outs(&mut t, &[Up(Win)]), vec![PttUp]);
        assert_eq!(outs(&mut t, &[Up(Ctrl)]), vec![]);
        let mut t2 = ChordTracker::default();
        outs(&mut t2, &[Down(Ctrl), Down(Win)]);
        assert_eq!(outs(&mut t2, &[Up(Ctrl), Up(Win)]), vec![PttUp]);
    }

    #[test]
    fn other_key_during_ptt_aborts_and_it_works_again_after() {
        let mut t = t();
        outs(&mut t, &[Down(Ctrl), Down(Win)]);
        assert_eq!(outs(&mut t, &[Down(Other(LEFT_ARROW))]), vec![PttAbort]);
        assert_eq!(outs(&mut t, &[Up(Other(LEFT_ARROW)), Up(Win), Up(Ctrl)]), vec![]);
        assert_eq!(outs(&mut t, &[Down(Ctrl), Down(Win)]), vec![InjectMaskKey, PttDown]);
    }

    #[test]
    fn an_extra_modifier_cancels_push_to_talk() {
        let mut t = t();
        outs(&mut t, &[Down(Ctrl), Down(Win)]);
        assert_eq!(outs(&mut t, &[Down(Shift)]), vec![PttAbort]);
    }

    #[test]
    fn keys_already_held_do_not_start_it() {
        // Ctrl+Shift held, then Win: not exactly Ctrl+Win.
        let mut t = t();
        assert_eq!(outs(&mut t, &[Down(Ctrl), Down(Shift), Down(Win)]), vec![]);
        // A letter held while pressing Ctrl+Win.
        let mut t = ChordTracker::default();
        assert_eq!(outs(&mut t, &[Down(Other(0x41)), Down(Ctrl), Down(Win)]), vec![]);
    }

    #[test]
    fn key_repeat_does_not_retrigger() {
        let mut t = t();
        assert_eq!(outs(&mut t, &[Down(Ctrl), Down(Win), Down(Win), Down(Win), Down(Ctrl)]), vec![InjectMaskKey, PttDown]);
    }

    #[test]
    fn win_alone_does_nothing() {
        let mut t = t();
        assert_eq!(outs(&mut t, &[Down(Win), Up(Win)]), vec![]);
    }

    #[test]
    fn missed_key_up_is_corrected_by_sync() {
        let mut t = t();
        outs(&mut t, &[Down(Ctrl)]);
        assert_eq!(t.sync(no_mods(), |_| false), vec![]);
        assert_eq!(outs(&mut t, &[Down(Win)]), vec![], "Ctrl is really up");
    }

    #[test]
    fn missed_key_up_during_ptt_ends_it_on_sync() {
        let mut t = t();
        outs(&mut t, &[Down(Ctrl), Down(Win)]);
        assert_eq!(t.sync(Mods { ctrl: true, ..no_mods() }, |_| false), vec![PttUp]);
        assert_eq!(outs(&mut t, &[Up(Ctrl)]), vec![]);
    }

    #[test]
    fn sync_matching_state_changes_nothing() {
        let mut t = t();
        outs(&mut t, &[Down(Ctrl), Down(Win)]);
        assert_eq!(t.sync(Mods { ctrl: true, win: true, ..no_mods() }, |_| false), vec![]);
        assert_eq!(outs(&mut t, &[Up(Win)]), vec![PttUp]);
    }

    #[test]
    fn a_stuck_other_key_is_cleared_by_sync() {
        let mut t = t();
        outs(&mut t, &[Down(Other(0x41))]); // its up was never seen
        t.sync(no_mods(), |_| false);
        assert_eq!(outs(&mut t, &[Down(Ctrl), Down(Win)]), vec![InjectMaskKey, PttDown]);
    }

    // ---- Hands-free ----

    #[test]
    fn hands_free_starts_on_space_and_letting_go_does_not_stop_it() {
        let mut t = t();
        // Holding Ctrl+Win starts push to talk; Space locks it on.
        assert_eq!(outs(&mut t, &[Down(Ctrl), Down(Win)]), vec![InjectMaskKey, PttDown]);
        let r = t.feed(Down(Other(SPACE)));
        assert_eq!(r.outputs, vec![LockHandsFree]);
        assert!(r.swallow, "Space isn't typed into the app");
        assert!(t.feed(Up(Other(SPACE))).swallow);
        assert_eq!(outs(&mut t, &[Up(Win), Up(Ctrl)]), vec![], "still recording");
        // Pressing the hands-free shortcut again finishes.
        assert_eq!(outs(&mut t, &[Down(Ctrl), Down(Win)]), vec![InjectMaskKey, PttUp]);
        assert_eq!(outs(&mut t, &[Down(Other(SPACE)), Up(Other(SPACE)), Up(Win), Up(Ctrl)]), vec![]);
        // And it all works again.
        assert_eq!(outs(&mut t, &[Down(Ctrl), Down(Win)]), vec![InjectMaskKey, PttDown]);
    }

    #[test]
    fn hands_free_ignores_typing_and_esc_cancels() {
        let mut t = t();
        outs(&mut t, &[Down(Ctrl), Down(Win), Down(Other(SPACE)), Up(Other(SPACE)), Up(Win), Up(Ctrl)]);
        assert_eq!(outs(&mut t, &[Down(Other(0x41)), Up(Other(0x41))]), vec![], "a stray key doesn't stop it");
        let r = t.feed(Down(Other(ESC)));
        assert_eq!(r.outputs, vec![PttAbort]);
        assert!(r.swallow);
    }

    #[test]
    fn hands_free_shortcut_without_push_to_talk_first() {
        let mut s = Shortcuts::default();
        s.set(ShortcutId::HandsFree, Combo { key: Some(F8), ..Default::default() }).unwrap();
        let mut t = ChordTracker::new(s);
        assert_eq!(outs(&mut t, &[Down(Other(F8))]), vec![PttDown]);
        assert_eq!(outs(&mut t, &[Up(Other(F8))]), vec![]);
        assert_eq!(outs(&mut t, &[Down(Other(F8))]), vec![PttUp]);
    }

    // ---- Paste last ----

    #[test]
    fn alt_shift_z_pastes_last_and_hides_the_z() {
        let mut t = t();
        assert_eq!(outs(&mut t, &[Down(Alt), Down(Shift)]), vec![]);
        let r = t.feed(Down(Other(Z)));
        assert_eq!(r.outputs, vec![InjectMaskKey, PasteLast]);
        assert!(r.swallow);
        assert!(t.feed(Up(Other(Z))).swallow);
        assert_eq!(outs(&mut t, &[Up(Shift), Up(Alt)]), vec![]);
        assert_eq!(outs(&mut t, &[Down(Alt), Down(Shift), Down(Other(Z))]), vec![InjectMaskKey, PasteLast], "again");
    }

    #[test]
    fn plain_z_is_never_hidden() {
        let mut t = t();
        let r = t.feed(Down(Other(Z)));
        assert_eq!(r, Reaction::default());
        assert!(!t.feed(Up(Other(Z))).swallow);
    }

    // ---- Changed shortcuts ----

    #[test]
    fn a_changed_push_to_talk_is_used_live() {
        let mut t = t();
        let mut s = Shortcuts::default();
        s.set(ShortcutId::PushToTalk, Combo { key: Some(F8), ..Default::default() }).unwrap();
        t.set_shortcuts(s);
        assert_eq!(outs(&mut t, &[Down(Ctrl), Down(Win), Up(Win), Up(Ctrl)]), vec![], "Ctrl+Win no longer dictates");
        let r = t.feed(Down(Other(F8)));
        assert_eq!(r.outputs, vec![PttDown], "F8 needs no mask key");
        assert!(r.swallow);
        assert_eq!(outs(&mut t, &[Up(Other(F8))]), vec![PttUp]);
    }

    // ---- Recording a new shortcut ----

    #[test]
    fn capture_reports_keys_hides_them_and_finishes_on_release() {
        let mut t = t();
        t.start_capture();
        let r = t.feed(Down(Ctrl));
        assert!(r.swallow);
        assert_eq!(r.outputs, vec![CaptureUpdate(Combo::mods_only(true, false, false, false))]);
        let r = t.feed(Down(Alt));
        assert_eq!(r.outputs, vec![CaptureUpdate(Combo::mods_only(true, false, true, false))]);
        let r = t.feed(Down(Other(SPACE)));
        let want = Combo { key: Some(SPACE), ..Combo::mods_only(true, false, true, false) };
        assert_eq!(r.outputs, vec![CaptureUpdate(want)]);
        assert!(t.feed(Up(Other(SPACE))).swallow);
        assert!(outs(&mut t, &[Up(Alt)]).is_empty());
        assert_eq!(t.feed(Up(Ctrl)), Reaction { outputs: vec![CaptureDone(want)], swallow: true });
        assert!(!t.capturing());
    }

    #[test]
    fn capture_never_starts_a_dictation() {
        let mut t = t();
        t.start_capture();
        let o = outs(&mut t, &[Down(Ctrl), Down(Win), Up(Win), Up(Ctrl)]);
        assert_eq!(o.last(), Some(&CaptureDone(Combo::mods_only(true, true, false, false))));
        assert!(!o.contains(&PttDown) && !o.contains(&InjectMaskKey), "{o:?}");
    }

    #[test]
    fn esc_cancels_capture_but_counts_after_other_keys() {
        let mut t = t();
        t.start_capture();
        assert_eq!(t.feed(Down(Other(ESC))).outputs, vec![CaptureCancelled]);
        assert!(!t.capturing());
        assert!(t.feed(Up(Other(ESC))).swallow, "its key-up stays hidden too");
        t.start_capture();
        outs(&mut t, &[Down(Ctrl)]);
        assert_eq!(t.feed(Down(Other(ESC))).outputs, vec![CaptureUpdate(Combo { key: Some(ESC), ..Combo::mods_only(true, false, false, false) })]);
    }
    /// What the hook passes to `sync`: Windows' key state, which never shows a key the hook hid.
    fn windows_sees(mods: Mods, t: &mut ChordTracker, ev: KeyEvent) -> Reaction {
        t.sync(mods, |_| false);
        t.feed(ev)
    }

    #[test]
    fn hidden_keys_still_count_as_held_while_recording() {
        let mut t = t();
        t.start_capture();
        // Ctrl and Alt are hidden from Windows, so it reports neither as down.
        windows_sees(no_mods(), &mut t, Down(Ctrl));
        windows_sees(no_mods(), &mut t, Down(Alt));
        let r = windows_sees(no_mods(), &mut t, Up(Alt));
        assert_eq!(r.outputs, vec![], "Ctrl is still held: recording isn't finished");
        let r = windows_sees(no_mods(), &mut t, Up(Ctrl));
        assert_eq!(r.outputs, vec![CaptureDone(Combo::mods_only(true, false, true, false))]);
    }

    #[test]
    fn stopping_hands_free_with_its_own_shortcut_hides_the_space() {
        let mut t = t();
        outs(&mut t, &[Down(Ctrl), Down(Win), Down(Other(SPACE)), Up(Other(SPACE)), Up(Win), Up(Ctrl)]);
        // Ctrl+Win alone already stops it; the Space that follows must not reach Windows.
        assert_eq!(outs(&mut t, &[Down(Ctrl)]), vec![]);
        assert!(t.feed(Down(Win)).outputs.contains(&PttUp));
        assert_eq!(t.feed(Down(Other(SPACE))), Reaction { outputs: vec![], swallow: true });
        assert_eq!(t.feed(Up(Other(SPACE))), Reaction { outputs: vec![], swallow: true });
        // Another key in the same press is not part of a shortcut, so it goes through.
        assert_eq!(t.feed(Down(Other(Z))), Reaction { outputs: vec![], swallow: false });
    }

    #[test]
    fn holding_the_hidden_space_does_not_stop_hands_free() {
        let mut t = t();
        let held = Mods { ctrl: true, win: true, ..no_mods() };
        windows_sees(no_mods(), &mut t, Down(Ctrl));
        windows_sees(Mods { ctrl: true, ..no_mods() }, &mut t, Down(Win));
        let r = windows_sees(held, &mut t, Down(Other(SPACE)));
        assert_eq!(r, Reaction { outputs: vec![LockHandsFree], swallow: true });
        // Auto-repeat of the held Space: Windows doesn't know it's down (it was hidden).
        let r = windows_sees(held, &mut t, Down(Other(SPACE)));
        assert_eq!(r, Reaction { outputs: vec![], swallow: true });
    }
}
