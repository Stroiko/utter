# Downloads the llama.cpp server Utter bundles for smart formatting (the optional cleanup model).
# Run once before building; the installer ships these files.
#
# llama.cpp (MIT), https://github.com/ggml-org/llama.cpp, release b12655, Windows CPU x64 build,
# checked against a pinned SHA-256. Only the server and the libraries it loads are kept.

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'   # Invoke-WebRequest is very slow with the progress bar on

$Tag     = 'b12655'
$Zip     = "llama-$Tag-bin-win-cpu-x64.zip"
$ZipHash = '655857e8c4a795a0522743e4599395e0d7f829e812a3ed34216a8f6750f7c07d'
$License = "https://raw.githubusercontent.com/ggml-org/llama.cpp/$Tag/LICENSE"
$LicenseHash = '94f29bbed6a22c35b992c5c6ebf0e7c92f13b836b90f36f461c9cf2f0f1d010d'
$Dest    = Join-Path $PSScriptRoot '..\src-tauri\binaries\llama'

# The server and what it loads (the CPU backend picks the ggml-cpu-*.dll that suits the processor).
$Keep = @('llama-server.exe', 'llama-server-impl.dll', 'llama-common.dll', 'llama.dll', 'mtmd.dll',
          'ggml.dll', 'ggml-base.dll', 'ggml-cpu-*.dll', 'libomp.dll', 'LICENSE-LLVM-OpenMP')

New-Item -ItemType Directory -Force -Path $Dest | Out-Null
$tmp = Join-Path ([System.IO.Path]::GetTempPath()) "utter-llama-$Tag"
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
$zipPath = Join-Path $tmp $Zip

Write-Host "downloading  $Zip"
Invoke-WebRequest -Uri "https://github.com/ggml-org/llama.cpp/releases/download/$Tag/$Zip" -OutFile $zipPath
$got = (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLower()
if ($got -ne $ZipHash) { Remove-Item $zipPath; throw "checksum mismatch for $Zip ($got)" }

$unpacked = Join-Path $tmp 'unpacked'
Expand-Archive -Path $zipPath -DestinationPath $unpacked -Force
foreach ($pattern in $Keep) {
    Get-ChildItem -Path $unpacked -Recurse -Filter $pattern | Copy-Item -Destination $Dest -Force
}

$licensePath = Join-Path $Dest 'LICENSE-llama.cpp'
Invoke-WebRequest -Uri $License -OutFile $licensePath
$got = (Get-FileHash $licensePath -Algorithm SHA256).Hash.ToLower()
if ($got -ne $LicenseHash) { Remove-Item $licensePath; throw "checksum mismatch for the llama.cpp licence ($got)" }

Remove-Item -Recurse -Force $tmp
Write-Host "ok  $(Resolve-Path $Dest)"
