//! Spike (M2c Task 1): can UI Automation read the focused text field in a given app?
//! Prints facts about the field only, never its text.
//!
//! Run: cargo run --example uia_probe -- [delay_ms] [marker]
//! After `delay_ms` (default 3000) it inspects the focused element. If `marker` is given, it
//! reports whether the field's text contains it (so a typed test phrase can be checked without
//! printing anything the field holds).

use std::time::Duration;

use windows::core::Interface;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationTextPattern, IUIAutomationValuePattern, UIA_TextPatternId, UIA_ValuePatternId,
};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let delay: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(3000);
    let marker = args.next();
    std::thread::sleep(Duration::from_millis(delay));

    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let el = uia.GetFocusedElement()?;
        let process = utter_lib::foreground::foreground_process_name().unwrap_or_else(|| "?".into());
        let control = el.CurrentControlType()?.0;
        let password = el.CurrentIsPassword()?.as_bool();
        let text_pattern = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok();
        let value_pattern = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok();

        let mut text: Option<String> = None;
        let mut via = "none";
        if !password {
            if let Some(tp) = &text_pattern {
                if let Ok(s) = tp.DocumentRange().and_then(|r| r.GetText(50_000)) {
                    text = Some(s.to_string());
                    via = "TextPattern";
                }
            }
            if text.as_deref().map_or(true, str::is_empty) {
                if let Some(vp) = &value_pattern {
                    if let Ok(s) = vp.CurrentValue() {
                        text = Some(s.to_string());
                        via = "ValuePattern";
                    }
                }
            }
        }
        let len = text.as_ref().map(|t| t.chars().count());
        let has_marker = match (&marker, &text) {
            (Some(m), Some(t)) => if t.contains(m.as_str()) { "yes" } else { "no" },
            _ => "n/a",
        };
        let _ = el.as_raw();
        println!(
            "process={process} control={control} text_pattern={} value_pattern={} password={password} read_via={via} len={} marker={has_marker}",
            text_pattern.is_some(),
            value_pattern.is_some(),
            len.map_or("-".to_string(), |l| l.to_string())
        );
    }
    Ok(())
}
