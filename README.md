# Utter

Free, open-source voice dictation for Windows. Hold a hotkey, speak, let go, and clean, punctuated
text appears wherever your cursor is, in any app. Speech recognition runs on your own PC: no account,
no subscription, no telemetry, and no graphics card required.

**Status:** in development.

## Runs in the system tray

Closing Utter's window doesn't stop dictation: Utter keeps running in the system tray (on
Windows 11, new icons start under the **^** arrow next to the clock; drag Utter's onto the taskbar
to keep it in view), and says so the first time. Click the icon to open the window again;
right-click it and choose **Quit Utter** to stop Utter completely. Started with Windows, Utter goes
straight to the tray without opening a window. To have the window's close button quit Utter
instead, turn off Settings → Startup and tray → "Keep Utter running when I close the window".

## Learning from your corrections

If you retype a word right after Utter pastes it (say "reducibility" → "Medusa"), Utter offers to
add the new word to your dictionary. To notice, it reads the text field you pasted into through
Windows UI Automation, for at most 30 seconds after each paste, and compares only the text it
pasted; it never stores the rest of the field and never reads password boxes. Before offering a
word it re-listens to that dictation's audio (kept in memory, not saved) to check you really said
it. Nothing is saved unless you click **Add**. Turn it off in Settings → Privacy → "Learn from my
corrections".

## Building from source

You need Rust (MSVC toolchain), Node 22 + pnpm, the Visual Studio 2022 C++ Build Tools, and CMake
(`winget install Kitware.CMake`, or point the `CMAKE` environment variable at the `cmake.exe` that
ships with the VS Build Tools). Then:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\fetch-model.ps1   # ~540 MB, once
powershell -ExecutionPolicy Bypass -File scripts\fetch-llama.ps1   # ~47 MB, once (smart formatting's server)
powershell -ExecutionPolicy Bypass -File scripts\fetch-vcruntime.ps1   # after fetch-llama; before building an installer
pnpm install
pnpm tauri dev
```

Set `UTTER_DATA_DIR` to a folder to run with a separate history and dictionary (handy for demos).
To check accuracy on your own voice, turn on audio saving in Settings, mark a few dictations
"Use for testing" on Home, then run `cargo run --release --example bench_real` in `src-tauri`.

## Credits

- Speech recognition: [NVIDIA Parakeet TDT 0.6B v2](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2),
  licensed under [CC-BY-4.0](https://creativecommons.org/licenses/by/4.0/). Model by NVIDIA.
  Utter uses the [GGUF conversion](https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v2-gguf)
  (Q5_K_M) published by the transcribe.cpp project, also CC-BY-4.0. Utter downloads it once, on first
  run, from this repository's [`speech-model-v1`](https://github.com/Stroiko/utter/releases/tag/speech-model-v1)
  release, where it's re-hosted unchanged.
- Speech engine: [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) (MIT), whose
  phrase boosting powers Utter's personal dictionary.
- Smart formatting (optional): Utter's cleanup model is a fine-tune of
  [Qwen3-0.6B](https://huggingface.co/Qwen/Qwen3-0.6B) (Apache-2.0, by the Qwen team), run with
  [llama.cpp](https://github.com/ggml-org/llama.cpp) (MIT). The training scripts are in `training/`;
  the model file is published as a GitHub Release asset with Qwen's licence.
- The installer includes Microsoft's Visual C++ runtime DLLs (`msvcp140.dll`, `vcruntime140.dll`,
  `vcruntime140_1.dll`), redistributed as Microsoft permits, so Utter runs on PCs without the VC++
  Redistributable.
- Architecture inspired by [Handy](https://github.com/cjpais/Handy) (MIT).

## License

[MIT](LICENSE)
