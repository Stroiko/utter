# Utter M2d: microphone picker + "you're talking" indicator

**Why:** Kevin's Windows default input was a webcam mic (Razer Kiyo Pro Ultra) that sends ~1 s of
silence after opening, so the first words of every dictation were lost. Switching the default to the
Shure MV7+ fixed it (voice from 0.2 s, 10–20 dB louder). Utter should let the user pick the mic
without changing the Windows default. Kevin also asked for a small on-screen sign that Utter is
listening.

**Decisions (defaults; Kevin can change):** indicator bottom-centre above the taskbar, shown only
while dictating, on by default with a Settings switch. Mic choice stored by Windows endpoint ID (the name kept
only for display); if that device is missing, Utter falls back to the Windows default and says so in the log.

## Global constraints (unchanged)
All M1/M2/M2b/M2c constraints. In particular: no network, logs carry counts/status only (device
names are OK, never audio or text), no focus stealing, the mic is only open while dictating.

## Task 1: Microphone picker
- `store/settings.rs`: `mic_device()` (endpoint ID), `mic_device_name()`,
  `set_mic_device(Option<(id, name)>)`.
- `audio`: `input_devices() -> (Vec<MicInfo>, Option<MicInfo>)` (no panicking name reads),
  `MicRecorder::new(choice)` opens the chosen device by ID, else the default.
- Commands `mic_list`, `settings_set_mic`; `Settings` gains `mic_device`.
- Settings page: "Microphone" select ("Windows default (<name>)" + devices).
- Tests: choose_device exact / missing / none; setting roundtrip.

## Task 2: Indicator
- `MicRecorder` keeps a live level (RMS of the latest audio chunk, atomic).
- `indicator.rs`: window `indicator` (transparent, undecorated, always on top, skip taskbar, not
  focusable, click-through), bottom-centre of the primary work area; shown on `recording`, pulses
  on `transcribing`, hidden on `idle`. A 50 ms ticker sends the level while recording.
- Setting `show_indicator` (on by default) + Settings switch.
- `indicator.html` + `src/indicator/*`: honey bars driven by the level; dots while working.
- Tests: setting default/roundtrip; level math.

## Done when
`cargo test`, `pnpm build` pass; Kevin sees the pill while dictating (focus stays in his app) and
can pick the Shure in Settings with the Windows default left on the webcam.
