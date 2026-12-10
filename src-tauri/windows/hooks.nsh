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
  ; "Delete app data" (never during an update): Utter's own files in %LOCALAPPDATA%\Utter, named
  ; one by one because that folder may also be the install folder: the history database, saved
  ; audio, the downloaded models and installers. Then the folder itself, only if nothing is left.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    Delete "$LOCALAPPDATA\Utter\utter.db"
    Delete "$LOCALAPPDATA\Utter\utter.db-wal"
    Delete "$LOCALAPPDATA\Utter\utter.db-shm"
    RMDir /r "$LOCALAPPDATA\Utter\audio"
    RMDir /r "$LOCALAPPDATA\Utter\models"
    RMDir /r "$LOCALAPPDATA\Utter\updates"
    RMDir "$LOCALAPPDATA\Utter"
  ${EndIf}
!macroend
