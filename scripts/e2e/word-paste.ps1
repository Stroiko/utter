# The Word part of the Snippets end-to-end check (only run with `snippets.mjs --word`).
# Opens a new document in its own Word instance, holds Utter's hotkey (hold-hotkey.ps1) while that
# document is in front, waits for the paste, and reads back what Word made of it: the text, whether
# "Kevin" is bold, the list paragraphs, the hyperlinks, and the font the paste arrived in next to
# the document's default font. The document is closed unsaved and that Word instance quits.
#
# The caller puts the clip to dictate in place first (UTTER_TEST_AUDIO). Prints one line of JSON.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File word-paste.ps1 [-Milliseconds 900] [-TimeoutSeconds 20]

param(
    [int]$Milliseconds = 900,
    [int]$TimeoutSeconds = 20
)

$ErrorActionPreference = 'Stop'
$hotkey = Join-Path $PSScriptRoot 'hold-hotkey.ps1'

try {
    $word = New-Object -ComObject Word.Application
}
catch {
    Write-Output (@{ installed = $false; error = "$_" } | ConvertTo-Json -Compress)
    exit 0
}

$result = [ordered]@{ installed = $true }
$doc = $null
try {
    $word.DisplayAlerts = 0 # wdAlertsNone
    $word.Visible = $true
    $doc = $word.Documents.Add()
    $result.defaultFont = $doc.Styles.Item(-1).Font.Name # wdStyleNormal

    # A title no other window has, so the hotkey script can tell this document is in front.
    $title = 'Utter e2e ' + [guid]::NewGuid().ToString('N').Substring(0, 8)
    $word.ActiveWindow.Caption = $title
    $doc.Activate()
    $word.Activate()
    Start-Sleep -Milliseconds 500

    # 'Continue': Windows PowerShell turns a native command's stderr into errors, and 'Stop' would
    # make the hotkey script's message abort this one.
    $ErrorActionPreference = 'Continue'
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $hotkey -Milliseconds $Milliseconds -ExpectTitle $title | Out-Null
    $result.hotkeyExit = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($LASTEXITCODE -eq 0) {
        $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
        while ((Get-Date) -lt $deadline -and $doc.Content.Text.Trim().Length -eq 0) {
            Start-Sleep -Milliseconds 250
        }
        # Let the whole paste land before reading.
        Start-Sleep -Milliseconds 700

        $result.text = $doc.Content.Text
        $kevin = $doc.Content
        if ($kevin.Find.Execute('Kevin')) {
            # Word's True is -1; a mixed range gives 9999999.
            $result.kevinBold = ($kevin.Font.Bold -eq -1) -or ($kevin.Font.Bold -eq $true)
        }
        else {
            $result.kevinBold = $null
        }
        $result.listParagraphs = $doc.ListParagraphs.Count
        $result.hyperlinks = @($doc.Hyperlinks | ForEach-Object { $_.Address })
        if ($doc.Content.Text.Trim().Length -gt 0) {
            $result.pasteFont = $doc.Paragraphs.Item(1).Range.Characters.Item(1).Font.Name
        }
    }
}
catch {
    $result.error = "$_"
}
finally {
    try { if ($doc) { $doc.Close(0) } } catch { } # wdDoNotSaveChanges
    try { $word.Quit(0) } catch { }
    [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($word)
}

Write-Output ($result | ConvertTo-Json -Compress)
