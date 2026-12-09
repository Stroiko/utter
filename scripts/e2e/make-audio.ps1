# Writes the spoken test clips for the Snippets end-to-end check with Windows' built-in
# text-to-speech, offline, as 16 kHz mono 16-bit WAVs (what Utter's test switch reads).
#
#   alone.wav  "My email signature."                          (the long trigger, said alone)
#   mid.wav    "Please use my email signature for this one."  (the long trigger mid-sentence)
#   short.wav  "Send it to my email today."                   (only the shorter trigger)
#   none.wav   "The weather is nice today."                   (no trigger)
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File make-audio.ps1 -OutDir <dir>

param(
    [Parameter(Mandatory = $true)][string]$OutDir
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech

$clips = [ordered]@{
    alone = 'My email signature.'
    mid   = 'Please use my email signature for this one.'
    short = 'Send it to my email today.'
    none  = 'The weather is nice today.'
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(
    16000,
    [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,
    [System.Speech.AudioFormat.AudioChannel]::Mono)

$synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
try {
    foreach ($name in $clips.Keys) {
        $path = Join-Path $OutDir "$name.wav"
        $synth.SetOutputToWaveFile($path, $format)
        $synth.Speak($clips[$name])
        # Closes the file.
        $synth.SetOutputToNull()
        Write-Output "$name.wav: $($clips[$name])"
    }
}
finally {
    $synth.Dispose()
}
