# Generates the speech test clips in src-tauri/tests/fixtures with the Windows built-in
# text-to-speech voice. The clips aren't kept in the repo; run this once before the ASR
# fixture tests (cargo test -- --ignored) or the bench_asr example.
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Speech

$dir = Join-Path $PSScriptRoot "..\src-tauri\tests\fixtures"
New-Item -ItemType Directory -Force $dir | Out-Null

$clips = [ordered]@{
    "sample-en.wav" = "Utter turns my voice into text on Windows, and it runs completely offline."
    "names-en.wav"  = "Deploy it with Kubernetes and Tauri, then ask Siobhan to review the Medusa build."
    # About two minutes, for long dictations (the long-dictation fixture test and bench_long).
    "long-en.wav"   = @"
Okay, so here is what I am thinking for the release next week. First, we need to finish the installer changes, because two testers could not start the app on older machines. I already pushed a fix for that, but I want someone else to confirm it on a clean laptop before we tell everyone to update.
Second, the history page needs a search box. People are dictating forty or fifty messages a day, and scrolling through all of them to find one sentence is painful. It does not have to be fancy. A simple text filter at the top of the list would be enough for now, and we can add dates later.
Third, I want to talk about long messages. When I dictate for a minute or two, there is a noticeable wait after I let go of the key, and I think that wait should stay short no matter how long I talk. Let us measure it properly, write the numbers down, and then decide whether it is worth changing how the audio is processed.
After that, please send a short note to the testers. Thank them for the feedback, tell them what changed, and ask them to keep reporting anything that feels slow or confusing. I would rather hear about ten small problems this week than find one big problem after we launch.
Finally, remind me to update the website. The download button still points to the old version, the screenshots show the previous theme, and the frequently asked questions do not mention that everything runs on your own computer without an internet connection. That is the main reason people choose this app, so it should be the first thing they read.
One more thing before I forget. The demo video is scheduled for Thursday afternoon, so I need the benchmark numbers by Wednesday night. If the new build is not ready by then, we will record with the current version and mention that a faster one is coming soon.
"@
}

$fmt = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000,
    [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,
    [System.Speech.AudioFormat.AudioChannel]::Mono)

foreach ($name in $clips.Keys) {
    $out = Join-Path $dir $name
    $s = New-Object System.Speech.Synthesis.SpeechSynthesizer
    try {
        $s.SetOutputToWaveFile($out, $fmt)
        $s.Speak($clips[$name])
    } finally {
        $s.Dispose()
    }
    # The words next to the clip, so bench_long can score a transcript against what was said.
    [System.IO.File]::WriteAllText([System.IO.Path]::ChangeExtension($out, "txt"), $clips[$name])
    Write-Host "wrote $out"
}
