; Utter's NSIS installer hooks (bundle.windows.nsis.installerHooks in tauri.conf.json).

; Uninstalling removes the Start with Windows entry, so Windows isn't left trying to start a missing
; exe. The user's choice (HKCU\Software\Utter, StartWithWindows) stays: the installer's "uninstall
; before installing" upgrade runs this too, and the new version restores the entry at its first
; start only if the user had it on. An update ($UpdateMode 1) keeps the entry as it is.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Utter"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "Utter"
  ${EndIf}
!macroend
