# Dev-only: downloads the Parakeet TDT 0.6B v2 int8 ONNX model that Utter uses.
# The app itself will do this on first run (milestone 7); this script is for development.
#
# Model: NVIDIA Parakeet TDT 0.6B v2 (CC-BY-4.0), https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2
# NVIDIA publishes only a .nemo checkpoint, so we use the ONNX export at
# https://huggingface.co/istupakov/parakeet-tdt-0.6b-v2-onnx (also CC-BY-4.0), pinned to one commit,
# with every file checked against a pinned SHA-256.

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'   # Invoke-WebRequest is very slow with the progress bar on

$Repo   = 'istupakov/parakeet-tdt-0.6b-v2-onnx'
$Commit = '0bbb45a3365852604aef28b538a8f066f4ccaa85'
$Dest   = Join-Path $env:LOCALAPPDATA 'Utter\models\parakeet-tdt-0.6b-v2-int8'

$Files = [ordered]@{
    'config.json'                   = '666903c76b9798caf2c210afd4f6cd60b08a8dbf9800ec8d7a3bc0d2148ac466'
    'vocab.txt'                     = 'ec182b70dd42113aff6c5372c75cac58c952443eb22322f57bbd7f53977d497d'
    'nemo128.onnx'                  = 'a9fde1486ebfcc08f328d75ad4610c67835fea58c73ba57e3209a6f6cf019e9f'
    'decoder_joint-model.int8.onnx' = 'a449f49acd68979d418651dd2dcb737cc0f1bf0225e009e29ee326354edbf7d3'
    'encoder-model.int8.onnx'       = '3e0581fda6ab843888b51e56d7ee78b6d5bc3237ec113af1f732d1d5286aa155'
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
