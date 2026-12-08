//! Pure logic for the Ctrl+Win hold chord. Fed raw key events by the low-level hook; decides
//! when push-to-talk starts/ends and when to inject a mask key so releasing Win doesn't open Start.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Ctrl,
    Win,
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
    PttDown,
    PttUp,
    /// Another key joined the chord (e.g. Ctrl+Win+Left switches desktops): drop the recording.
    PttAbort,
    /// Send a harmless key now, while Win is still held, so releasing Win doesn't open the Start menu.
    /// (Injected input is queued after the current event, so injecting at Win-up would be too late.)
    InjectMaskKey,
}

#[derive(Debug, Default)]
pub struct ChordTracker {
    ctrl: bool,
    win: bool,
    /// Push-to-talk is currently held.
    active: bool,
    /// The chord was aborted; don't restart until both keys are released.
    aborted: bool,
}

impl ChordTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Corrects the tracked modifier state from the physical key state. Low-level hooks miss
    /// key-ups on the secure desktop (Ctrl+Alt+Del, UAC) and in elevated windows; without this a
    /// stuck flag would start the mic on the next tap of the other key.
    pub fn sync(&mut self, ctrl_down: bool, win_down: bool) -> Vec<ChordOutput> {
        let mut out = Vec::new();
        if self.active && !(ctrl_down && win_down) {
            self.active = false;
            out.push(ChordOutput::PttUp);
        }
        self.ctrl = ctrl_down;
        self.win = win_down;
        if !ctrl_down && !win_down {
            self.aborted = false;
        }
        out
    }

    pub fn feed(&mut self, ev: KeyEvent) -> Vec<ChordOutput> {
        let mut out = Vec::new();
        match ev {
            KeyEvent::Down(Key::Ctrl) => self.ctrl = true,
            KeyEvent::Down(Key::Win) => self.win = true,
            KeyEvent::Down(Key::Other(_)) => {
                if self.active {
                    self.active = false;
                    self.aborted = true;
                    out.push(ChordOutput::PttAbort);
                }
                return out;
            }
            KeyEvent::Up(Key::Ctrl) => {
                self.ctrl = false;
                if self.active {
                    self.active = false;
                    out.push(ChordOutput::PttUp);
                }
            }
            KeyEvent::Up(Key::Win) => {
                self.win = false;
                if self.active {
                    self.active = false;
                    out.push(ChordOutput::PttUp);
                }
            }
            KeyEvent::Up(Key::Other(_)) => return out,
        }

        if !self.ctrl && !self.win {
            self.aborted = false;
        }
        if self.ctrl && self.win && !self.active && !self.aborted {
            self.active = true;
            out.push(ChordOutput::InjectMaskKey);
            out.push(ChordOutput::PttDown);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ChordOutput::*;
    use Key::*;
    use KeyEvent::*;

    const LEFT_ARROW: u32 = 0x25;

    fn feed_all(t: &mut ChordTracker, evs: &[KeyEvent]) -> Vec<ChordOutput> {
        evs.iter().flat_map(|e| t.feed(*e)).collect()
    }

    #[test]
    fn ctrl_then_win_starts_ptt() {
        let mut t = ChordTracker::new();
        assert_eq!(t.feed(Down(Ctrl)), vec![]);
        assert_eq!(t.feed(Down(Win)), vec![InjectMaskKey, PttDown]);
    }

    #[test]
    fn win_then_ctrl_starts_ptt() {
        let mut t = ChordTracker::new();
        assert_eq!(t.feed(Down(Win)), vec![]);
        assert_eq!(t.feed(Down(Ctrl)), vec![InjectMaskKey, PttDown]);
    }

    #[test]
    fn releasing_win_ends_ptt() {
        let mut t = ChordTracker::new();
        feed_all(&mut t, &[Down(Ctrl), Down(Win)]);
        assert_eq!(t.feed(Up(Win)), vec![PttUp]);
        assert_eq!(t.feed(Up(Ctrl)), vec![]);
    }

    #[test]
    fn releasing_ctrl_first_ends_ptt() {
        let mut t = ChordTracker::new();
        feed_all(&mut t, &[Down(Ctrl), Down(Win)]);
        assert_eq!(t.feed(Up(Ctrl)), vec![PttUp]);
        assert_eq!(t.feed(Up(Win)), vec![]);
    }

    #[test]
    fn other_key_during_chord_aborts() {
        let mut t = ChordTracker::new();
        feed_all(&mut t, &[Down(Ctrl), Down(Win)]);
        assert_eq!(t.feed(Down(Other(LEFT_ARROW))), vec![PttAbort]);
        let rest = feed_all(&mut t, &[Up(Other(LEFT_ARROW)), Up(Win), Up(Ctrl)]);
        assert!(!rest.contains(&PttUp), "{rest:?}");
        assert!(!rest.contains(&PttDown), "{rest:?}");
    }

    #[test]
    fn chord_works_again_after_abort() {
        let mut t = ChordTracker::new();
        feed_all(&mut t, &[Down(Ctrl), Down(Win), Down(Other(LEFT_ARROW)), Up(Other(LEFT_ARROW)), Up(Win), Up(Ctrl)]);
        assert_eq!(feed_all(&mut t, &[Down(Ctrl), Down(Win)]), vec![InjectMaskKey, PttDown]);
    }

    #[test]
    fn missed_ctrl_up_is_corrected_by_sync() {
        // Ctrl+Alt+Del: the hook never sees Ctrl go up.
        let mut t = ChordTracker::new();
        t.feed(Down(Ctrl));
        assert_eq!(t.sync(false, false), vec![]);
        assert_eq!(t.feed(Down(Win)), vec![]);
    }

    #[test]
    fn missed_key_up_during_chord_ends_ptt_on_sync() {
        let mut t = ChordTracker::new();
        feed_all(&mut t, &[Down(Ctrl), Down(Win)]);
        assert_eq!(t.sync(true, false), vec![PttUp]);
        assert_eq!(t.feed(Up(Ctrl)), vec![]);
    }

    #[test]
    fn sync_matching_state_changes_nothing() {
        let mut t = ChordTracker::new();
        feed_all(&mut t, &[Down(Ctrl), Down(Win)]);
        assert_eq!(t.sync(true, true), vec![]);
        assert_eq!(t.feed(Up(Win)), vec![PttUp]);
    }

    #[test]
    fn win_alone_emits_nothing() {
        let mut t = ChordTracker::new();
        assert_eq!(feed_all(&mut t, &[Down(Win), Up(Win)]), vec![]);
    }

    #[test]
    fn key_repeat_downs_do_not_retrigger() {
        let mut t = ChordTracker::new();
        let out = feed_all(&mut t, &[Down(Ctrl), Down(Win), Down(Win), Down(Win), Down(Ctrl)]);
        assert_eq!(out, vec![InjectMaskKey, PttDown]);
    }
}
