//! Which keystroke pastes in which app.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteCombo {
    CtrlV,
    /// IDEs and terminals, where Ctrl+V is unreliable or means something else.
    ShiftInsert,
}

const SHIFT_INSERT_APPS: &[&str] = &[
    "code.exe",
    "cursor.exe",
    "windsurf.exe",
    "windowsterminal.exe",
    "conhost.exe",
    "wezterm-gui.exe",
    "alacritty.exe",
    "mintty.exe",
    "putty.exe",
];

/// Shells that paste with Ctrl+V but still run what's typed: the PowerShell ISE console.
const OTHER_TERMINALS: &[&str] = &["powershell_ise.exe"];

/// Terminals and editors with built-in terminals, where a pasted line break can run a command.
pub fn is_terminal(process_name: &str) -> bool {
    let name = process_name.to_ascii_lowercase();
    SHIFT_INSERT_APPS.contains(&name.as_str()) || OTHER_TERMINALS.contains(&name.as_str())
}

pub fn combo_for(process_name: &str) -> PasteCombo {
    let name = process_name.to_ascii_lowercase();
    if SHIFT_INSERT_APPS.contains(&name.as_str()) {
        PasteCombo::ShiftInsert
    } else {
        PasteCombo::CtrlV
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ides_and_terminals_use_shift_insert() {
        assert_eq!(combo_for("Code.exe"), PasteCombo::ShiftInsert);
        assert_eq!(combo_for("windowsterminal.exe"), PasteCombo::ShiftInsert);
        assert_eq!(combo_for("Cursor.exe"), PasteCombo::ShiftInsert);
        assert!(is_terminal("mintty.exe"), "Git Bash");
        assert!(is_terminal("PowerShell_ISE.exe"));
        assert_eq!(combo_for("powershell_ise.exe"), PasteCombo::CtrlV);
    }

    #[test]
    fn everything_else_uses_ctrl_v() {
        assert_eq!(combo_for("notepad.exe"), PasteCombo::CtrlV);
        assert_eq!(combo_for("slack.exe"), PasteCombo::CtrlV);
    }
}
