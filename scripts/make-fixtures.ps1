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
    Write-Host "wrote $out"
}
