; Utter's NSIS installer hooks (bundle.windows.nsis.installerHooks in tauri.conf.json).

; Uninstalling removes Start with Windows, so Windows isn't left trying to start a missing exe.
; An update also runs the old uninstaller; it keeps the entry then ($UpdateMode is 1).
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Utter"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "Utter"
  ${EndIf}
!macroend
