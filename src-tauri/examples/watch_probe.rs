//! Checks the correction watch against a real app: captures the focused field of the foreground
//! app, finds `pasted` in it, and reports the correction once the user (or a test script) fixes a
//! word. Prints only whether the field and paste were found and the size of the fix, never words.
//!
//! Run: cargo run --example watch_probe -- "<pasted text>"

use std::time::Instant;

use utter_lib::corrections::uia::{capture_focused, init_thread};
use utter_lib::corrections::{Field, Session, Step, POLL_EVERY};

fn main() -> anyhow::Result<()> {
    let pasted = std::env::args().nth(1).ok_or_else(|| anyhow::anyhow!("usage: watch_probe <pasted text>"))?;
    std::thread::sleep(std::time::Duration::from_millis(500));
    anyhow::ensure!(init_thread(), "COM init failed");
    let pid = utter_lib::foreground::process_id_of(unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as isize)
        .ok_or_else(|| anyhow::anyhow!("no foreground window"))?;
    let mut field = match capture_focused(pid) {
        Ok(field) => field,
        Err(miss) => {
            println!("field: none ({miss:?})");
            return Ok(());
        }
    };
    let field: &mut dyn Field = &mut field;
    let Some(mut session) = Session::start(field, &pasted, Instant::now(), &mut |d| std::thread::sleep(d)) else {
        println!("field: found, paste: not found");
        return Ok(());
    };
    println!("field: found, paste: found; watching");
    let t0 = Instant::now();
    loop {
        std::thread::sleep(POLL_EVERY);
        let text = field.read();
        if let Step::Done(c) = session.observe(text.as_deref(), Instant::now()) {
            match c {
                Some(c) => println!(
                    "correction after {} ms: {} word(s) -> {} word(s)",
                    t0.elapsed().as_millis(),
                    c.from.split_whitespace().count(),
                    c.to.split_whitespace().count()
                ),
                None => println!("no correction"),
            }
            return Ok(());
        }
    }
}
