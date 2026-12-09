//! Manual check: logs shortcut events from the global hook (default shortcuts) for 30 s.
//! Run: cargo run --example hotkey_log
//! Expect: hold Ctrl+Win -> PttDown, release -> PttUp, and the Start menu does NOT open.

use std::time::{Duration, Instant};

fn main() -> anyhow::Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    utter_lib::hotkey::spawn_hook(tx, Default::default(), false)?;
    println!("hook installed; hold Ctrl+Win (30 s)");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(30) {
        if let Ok(ev) = rx.recv_timeout(Duration::from_millis(200)) {
            println!("{:>6} ms  {:?}", start.elapsed().as_millis(), ev.output);
        }
    }
    Ok(())
}
