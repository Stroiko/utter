# Vendored crates

## ort-sys 2.0.0-rc.12 (MIT OR Apache-2.0, https://github.com/pykeio/ort)

Unmodified except `build/dynamic_link.rs` (search for `UTTER PATCH`). rc.12's build script finds
`target/<profile>` with `OUT_DIR.ancestors().nth(3)`, which breaks on newer Cargo's
`build/<pkg>/<hash>/out` layout and panics while copying `DirectML.dll`. The fix is backported
from ort-sys rc.15.

Why not just upgrade: transcribe-rs 0.3.12 needs ort rc.12's API (rc.14+ changed
`Session::builder`). Delete this folder and the `[patch.crates-io]` entry in
`src-tauri/Cargo.toml` once transcribe-rs supports ort rc.14 or newer.
