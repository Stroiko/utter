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

; An in-app update starts this installer and then Utter quits, after stopping the cleanup model's
; server (up to 30 s). An update runs passive, with no page to wait on, so wait here (up to 40 s)
; until Utter and the server have let go of their files. Otherwise the installer would kill Utter
; mid-shutdown and could find llama-server.exe still locked. An exe that is running can't be opened
; for writing; FileOpen "a" leaves the file as it is.
!macro UTTER_WAIT_FOR_FILE path
  ${If} ${FileExists} "${path}"
    StrCpy $R1 0
    ${Do}
      ClearErrors
      FileOpen $R0 "${path}" a
      ${IfNot} ${Errors}
        FileClose $R0
        ${Break}
      ${EndIf}
      ${If} $R1 >= 160
        ${Break}
      ${EndIf}
      Sleep 250
      IntOp $R1 $R1 + 1
    ${Loop}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  ${If} $UpdateMode = 1
    !insertmacro UTTER_WAIT_FOR_FILE "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro UTTER_WAIT_FOR_FILE "$INSTDIR\llama\llama-server.exe"
  ${EndIf}
!macroend
