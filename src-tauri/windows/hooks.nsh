; Utter's NSIS installer hooks (bundle.windows.nsis.installerHooks in tauri.conf.json).

; Uninstalling removes Start with Windows, so Windows isn't left trying to start a missing exe, and
; the "on by default" marker, so a reinstall starts fresh (Utter turns it on again at first run).
; An update also runs the old uninstaller; it keeps both then ($UpdateMode is 1).
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Utter"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "Utter"
    DeleteRegValue HKCU "Software\Utter" "AutostartDefaultApplied"
    DeleteRegKey /ifempty HKCU "Software\Utter"
  ${EndIf}
!macroend
