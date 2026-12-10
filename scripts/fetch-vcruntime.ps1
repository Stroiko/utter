# Copies the Microsoft Visual C++ runtime DLLs that Utter ships next to its programs. Run once
# before building an installer (after fetch-llama.ps1).
#
# utter.exe (the speech engine, transcribe.cpp) and the llama.cpp server are C++ built against the
# dynamic runtime, so they need msvcp140.dll, vcruntime140.dll and vcruntime140_1.dll. PCs without
# Visual Studio or the VC++ Redistributable don't have them ("MSVCP140.dll was not found").
# Shipping them in the app folder is Microsoft's "app-local" deployment: no admin prompt.
#
# Source: the Redist folder of the Visual Studio 2022 Build Tools on this PC (the copies Microsoft
# licenses for redistribution with an app).

$ErrorActionPreference = 'Stop'

$Dlls = @('msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll')

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (-not (Test-Path $vswhere)) { throw "vswhere.exe not found: install the Visual Studio 2022 Build Tools" }
$vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { throw "no Visual Studio install with the C++ tools found" }

$redist = Get-ChildItem (Join-Path $vs 'VC\Redist\MSVC') -Directory |
    Where-Object { $_.Name -match '^\d+\.\d+\.\d+$' } |
    Sort-Object { [version]$_.Name } -Descending |
    Select-Object -First 1
if (-not $redist) { throw "no VC Redist folder under $vs" }
$crt = Get-ChildItem (Join-Path $redist.FullName 'x64') -Directory -Filter 'Microsoft.VC*.CRT' | Select-Object -First 1
if (-not $crt) { throw "no x64 CRT folder under $($redist.FullName)" }

# Next to utter.exe, and next to llama-server.exe (Windows looks in each program's own folder).
$targets = @(
    (Join-Path $PSScriptRoot '..\src-tauri\binaries\vcruntime'),
    (Join-Path $PSScriptRoot '..\src-tauri\binaries\llama')
)
foreach ($dest in $targets) {
    New-Item -ItemType Directory -Force -Path $dest | Out-Null
    foreach ($dll in $Dlls) {
        Copy-Item (Join-Path $crt.FullName $dll) -Destination $dest -Force
    }
}
Write-Host "copied $($Dlls -join ', ') (VC++ $($redist.Name)) to src-tauri\binaries\vcruntime and \llama"
