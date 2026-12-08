# Dev-only: downloads the speech model Utter uses. The app itself will do this on first run
# (installer milestone); this script is for development.
#
# Model: NVIDIA Parakeet TDT 0.6B v2 (CC-BY-4.0), https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2
# NVIDIA publishes a .nemo checkpoint; Utter runs the Q5_K_M GGUF conversion published by the
# transcribe.cpp project (also CC-BY-4.0) at https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v2-gguf,
# pinned to one commit and checked against a pinned SHA-256.

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'   # Invoke-WebRequest is very slow with the progress bar on

$Repo   = 'handy-computer/parakeet-tdt-0.6b-v2-gguf'
$Commit = '58239cf6d0ecb0af921e7936c1e5e0a8dba91dbb'
$Dest   = Join-Path $env:LOCALAPPDATA 'Utter\models\parakeet-tdt-0.6b-v2-gguf'

$Files = [ordered]@{
    'parakeet-tdt-0.6b-v2-Q5_K_M.gguf' = 'dfa904520b95451599683613fea47766c378c5fdf5d8cddf48151226b6eaec85'
}

New-Item -ItemType Directory -Force -Path $Dest | Out-Null

foreach ($name in $Files.Keys) {
    $expected = $Files[$name]
    $path = Join-Path $Dest $name
    if ((Test-Path $path) -and ((Get-FileHash $path -Algorithm SHA256).Hash.ToLower() -eq $expected)) {
        Write-Host "ok (cached)  $name"
        continue
    }
    $url = "https://huggingface.co/$Repo/resolve/$Commit/$name"
    Write-Host "downloading  $name"
    Invoke-WebRequest -Uri $url -OutFile "$path.part" -UseBasicParsing
    $actual = (Get-FileHash "$path.part" -Algorithm SHA256).Hash.ToLower()
    if ($actual -ne $expected) {
        Remove-Item "$path.part"
        throw "SHA-256 mismatch for $name`n  expected $expected`n  got      $actual"
    }
    Move-Item -Force "$path.part" $path
    Write-Host "ok           $name"
}

Write-Host "`nModel ready at $Dest"
