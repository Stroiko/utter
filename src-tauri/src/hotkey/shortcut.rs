//! Shortcuts the user can change: what keys make up each one, their names, and which choices are
//! allowed.

use serde::{Deserialize, Serialize};

pub const VK_ESCAPE: u32 = 0x1B;
const VK_SPACE: u32 = 0x20;

/// A set of modifiers plus at most one other key, e.g. Ctrl + Win, or Alt + Shift + Z.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Combo {
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub win: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
    /// Windows virtual-key code of the one non-modifier key, if any.
    #[serde(default)]
    pub key: Option<u32>,
}

/// Which modifiers are held. Left and right count the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    pub ctrl: bool,
    pub win: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Mods {
    pub fn any(&self) -> bool {
        self.ctrl || self.win || self.alt || self.shift
    }

    fn count(&self) -> usize {
        [self.ctrl, self.win, self.alt, self.shift].iter().filter(|b| **b).count()
    }

    fn subset_of(&self, other: &Mods) -> bool {
        (!self.ctrl || other.ctrl) && (!self.win || other.win) && (!self.alt || other.alt) && (!self.shift || other.shift)
    }
}

impl Combo {
    pub const fn mods_only(ctrl: bool, win: bool, alt: bool, shift: bool) -> Self {
        Self { ctrl, win, alt, shift, key: None }
    }

    pub fn mods(&self) -> Mods {
        Mods { ctrl: self.ctrl, win: self.win, alt: self.alt, shift: self.shift }
    }

    pub fn is_empty(&self) -> bool {
        !self.mods().any() && self.key.is_none()
    }

    fn key_count(&self) -> usize {
        self.mods().count() + usize::from(self.key.is_some())
    }

    /// Win or Alt: releasing them alone would open Start or a menu bar.
    pub fn needs_mask(&self) -> bool {
        self.win || self.alt
    }

    /// Every key of `self` is in `other`, and `other` has more.
    pub fn strict_subset_of(&self, other: &Combo) -> bool {
        self != other && self.mods().subset_of(&other.mods()) && (self.key.is_none() || self.key == other.key)
    }

    /// Key names in the usual order, e.g. ["Ctrl", "Win", "Space"].
    pub fn labels(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.ctrl {
            out.push("Ctrl".to_string());
        }
        if self.win {
            out.push("Win".to_string());
        }
        if self.alt {
            out.push("Alt".to_string());
        }
        if self.shift {
            out.push("Shift".to_string());
        }
        if let Some(k) = self.key {
            out.push(key_name(k));
        }
        out
    }

    /// Why this can't be a shortcut, as a sentence for the UI.
    pub fn problem(&self) -> Option<&'static str> {
        let mods = self.mods();
        match self.key {
            _ if self.is_empty() => Some("Press at least one key."),
            Some(VK_ESCAPE) => Some("Esc is kept for cancelling a dictation."),
            None if mods.count() < 2 => Some("One key on its own is used by too many other things. Add another, like Ctrl + Win."),
            Some(k) if !mods.any() && !is_function_key(k) => Some("Add Ctrl, Alt or Win so typing doesn't set it off."),
            Some(k) if mods == (Mods { shift: true, ..Mods::default() }) && is_typed(k) => {
                Some("Shift plus a letter is just typing. Add Ctrl, Alt or Win.")
            }
            _ => None,
        }
    }
}

fn is_function_key(vk: u32) -> bool {
    (0x70..=0x87).contains(&vk)
}

/// Keys that type a character (letters, digits, punctuation, space).
fn is_typed(vk: u32) -> bool {
    vk == VK_SPACE || (0x30..=0x39).contains(&vk) || (0x41..=0x5A).contains(&vk) || (0xBA..=0xC0).contains(&vk) || (0xDB..=0xDE).contains(&vk)
}

pub fn key_name(vk: u32) -> String {
    let named = match vk {
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x13 => "Pause",
        0x14 => "Caps Lock",
        0x1B => "Esc",
        0x20 => "Space",
        0x21 => "Page Up",
        0x22 => "Page Down",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x2C => "Print Screen",
        0x2D => "Insert",
        0x2E => "Delete",
        0x91 => "Scroll Lock",
        0xBA => ";",
        0xBB => "=",
        0xBC => ",",
        0xBD => "-",
        0xBE => ".",
        0xBF => "/",
        0xC0 => "`",
        0xDB => "[",
        0xDC => "\\",
        0xDD => "]",
        0xDE => "'",
        _ => "",
    };
    if !named.is_empty() {
        return named.to_string();
    }
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk).map(String::from).unwrap_or_default(),
        0x60..=0x69 => format!("Num {}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => format!("Key {vk:#04X}"),
    }
}

/// The shortcuts in the Shortcuts dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutId {
    PushToTalk,
    HandsFree,
    PasteLast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcuts {
    pub push_to_talk: Combo,
    pub hands_free: Combo,
    pub paste_last: Combo,
}

impl Default for Shortcuts {
    /// Ctrl + Win (hold), Ctrl + Win + Space (hands-free), Alt + Shift + Z (paste last).
    fn default() -> Self {
        Self {
            push_to_talk: Combo::mods_only(true, true, false, false),
            hands_free: Combo { key: Some(VK_SPACE), ..Combo::mods_only(true, true, false, false) },
            paste_last: Combo { key: Some(0x5A), ..Combo::mods_only(false, false, true, true) },
        }
    }
}

impl Shortcuts {
    pub fn get(&self, id: ShortcutId) -> Combo {
        match id {
            ShortcutId::PushToTalk => self.push_to_talk,
            ShortcutId::HandsFree => self.hands_free,
            ShortcutId::PasteLast => self.paste_last,
        }
    }

    fn slot(&mut self, id: ShortcutId) -> &mut Combo {
        match id {
            ShortcutId::PushToTalk => &mut self.push_to_talk,
            ShortcutId::HandsFree => &mut self.hands_free,
            ShortcutId::PasteLast => &mut self.paste_last,
        }
    }

    /// Sets one shortcut, refusing combos that can't work or that clash with another shortcut.
    pub fn set(&mut self, id: ShortcutId, combo: Combo) -> Result<(), String> {
        if let Some(p) = combo.problem() {
            return Err(p.to_string());
        }
        let mut next = *self;
        *next.slot(id) = combo;
        next.clash(id)?;
        *self = next;
        Ok(())
    }

    /// Hands-free may be push to talk plus one key (hold Ctrl + Win, then tap Space to lock it on).
    fn may_contain(outer: ShortcutId, inner: ShortcutId, outer_c: &Combo, inner_c: &Combo) -> bool {
        outer == ShortcutId::HandsFree && inner == ShortcutId::PushToTalk && outer_c.key_count() == inner_c.key_count() + 1
    }

    /// Does shortcut `id` clash with another? Two can't share keys, and one can't be the start of another.
    fn clash(&self, id: ShortcutId) -> Result<(), String> {
        let mine = self.get(id);
        for other in ALL.into_iter().filter(|o| *o != id) {
            let theirs = self.get(other);
            if mine == theirs {
                return Err(format!("That's already the {} shortcut.", name(other)));
            }
            if mine.strict_subset_of(&theirs) && !Self::may_contain(other, id, &theirs, &mine) {
                return Err(format!("This would also go off every time you use {}.", name(other)));
            }
            if theirs.strict_subset_of(&mine) && !Self::may_contain(id, other, &mine, &theirs) {
                return Err(format!("{} would go off first, before you finish pressing this.", name(other)));
            }
        }
        Ok(())
    }

    pub fn check(&self) -> Result<(), String> {
        ALL.into_iter().try_for_each(|id| self.clash(id))
    }

    /// Stored shortcuts that don't pass the rules (hand-edited database) fall back to the defaults.
    pub fn sanitized(self) -> Self {
        let ok = [self.push_to_talk, self.hands_free, self.paste_last].iter().all(|c| c.problem().is_none()) && self.check().is_ok();
        if ok { self } else { Self::default() }
    }
}

const ALL: [ShortcutId; 3] = [ShortcutId::PushToTalk, ShortcutId::HandsFree, ShortcutId::PasteLast];

pub fn name(id: ShortcutId) -> &'static str {
    match id {
        ShortcutId::PushToTalk => "Push to talk",
        ShortcutId::HandsFree => "Hands-free",
        ShortcutId::PasteLast => "Paste last transcript",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const Z: u32 = 0x5A;
    const A: u32 = 0x41;
    const F8: u32 = 0x77;

    fn ctrl_win() -> Combo {
        Combo::mods_only(true, true, false, false)
    }

    #[test]
    fn defaults_are_wispr_style_and_valid() {
        let s = Shortcuts::default();
        assert_eq!(s.push_to_talk.labels(), ["Ctrl", "Win"]);
        assert_eq!(s.hands_free.labels(), ["Ctrl", "Win", "Space"]);
        assert_eq!(s.paste_last.labels(), ["Alt", "Shift", "Z"]);
        assert!(s.check().is_ok());
    }

    #[test]
    fn key_names_read_naturally() {
        assert_eq!(key_name(0x20), "Space");
        assert_eq!(key_name(Z), "Z");
        assert_eq!(key_name(0x37), "7");
        assert_eq!(key_name(F8), "F8");
        assert_eq!(key_name(0x87), "F24");
        assert_eq!(key_name(0x63), "Num 3");
        assert_eq!(key_name(0xBF), "/");
    }

    #[test]
    fn typing_keys_and_lone_keys_are_refused() {
        assert!(Combo { key: Some(A), ..Default::default() }.problem().is_some(), "plain A");
        assert!(Combo { key: Some(A), shift: true, ..Default::default() }.problem().is_some(), "Shift + A");
        assert!(Combo::mods_only(true, false, false, false).problem().is_some(), "Ctrl alone");
        assert!(Combo { key: Some(VK_ESCAPE), ctrl: true, ..Default::default() }.problem().is_some(), "Esc is reserved");
        assert!(Combo::default().problem().is_some(), "nothing");
    }

    #[test]
    fn sensible_choices_are_allowed() {
        assert_eq!(Combo { key: Some(F8), ..Default::default() }.problem(), None, "a function key alone");
        assert_eq!(Combo::mods_only(false, false, true, true).problem(), None, "Alt + Shift");
        assert_eq!(Combo { key: Some(A), ctrl: true, alt: true, ..Default::default() }.problem(), None, "Ctrl + Alt + A");
        assert_eq!(Combo { key: Some(F8), shift: true, ..Default::default() }.problem(), None, "Shift + F8");
    }

    #[test]
    fn a_shortcut_cannot_reuse_or_start_another() {
        let mut s = Shortcuts::default();
        let err = s.set(ShortcutId::PasteLast, ctrl_win()).unwrap_err();
        assert!(err.contains("Push to talk"), "{err}");
        let err = s.set(ShortcutId::PasteLast, Combo { key: Some(Z), ..ctrl_win() }).unwrap_err();
        assert!(err.contains("Push to talk would go off first"), "{err}");
        let err = s.set(ShortcutId::PushToTalk, Combo { key: Some(0x20), ..Combo::mods_only(true, true, true, false) }).unwrap_err();
        assert!(err.contains("Hands-free would go off first"), "{err}");
        let err = s.set(ShortcutId::PasteLast, Combo::mods_only(true, true, true, false)).unwrap_err();
        assert!(err.contains("Push to talk would go off first"), "{err}");
        assert_eq!(s, Shortcuts::default(), "a refused change leaves everything as it was");
    }

    #[test]
    fn hands_free_may_be_push_to_talk_plus_one_key() {
        let mut s = Shortcuts::default();
        s.set(ShortcutId::PushToTalk, Combo::mods_only(true, false, true, false)).unwrap_or_else(|e| panic!("{e}"));
        s.set(ShortcutId::HandsFree, Combo { key: Some(0x20), ..Combo::mods_only(true, false, true, false) }).unwrap();
        // Two keys more is no longer "push to talk, then tap one key".
        let mut t = Shortcuts::default();
        assert!(t.set(ShortcutId::HandsFree, Combo { key: Some(0x20), ..Combo::mods_only(true, true, true, false) }).is_err());
    }

    #[test]
    fn changing_push_to_talk_works_and_bad_stored_values_reset() {
        let mut s = Shortcuts::default();
        s.set(ShortcutId::PushToTalk, Combo { key: Some(F8), ..Default::default() }).unwrap();
        assert_eq!(s.push_to_talk.labels(), ["F8"]);
        let broken = Shortcuts { paste_last: s.push_to_talk, ..s };
        assert_eq!(broken.sanitized(), Shortcuts::default());
    }
}
