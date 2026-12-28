!macro NSIS_HOOK_PREINSTALL
  ; Stop FileXIndexService only if it is currently running (e.g. during reinstall/upgrade),
  ; so filex-service.exe is not locked while copying updated binaries.
  nsExec::Exec '"$SYSDIR\cmd.exe" /C sc.exe query FileXIndexService | findstr /I "RUNNING START_PENDING"'
  Pop $0
  ${If} $0 == 0
    nsExec::Exec '"$SYSDIR\sc.exe" stop FileXIndexService'
    Pop $1
    ${If} $1 == 5
      ExecShellWait "runas" "$SYSDIR\cmd.exe" '/C sc.exe stop FileXIndexService >nul 2>&1 & timeout /t 1 /nobreak >nul' SW_HIDE
    ${EndIf}
    Sleep 600
  ${EndIf}
  nsExec::Exec '"$SYSDIR\taskkill.exe" /F /IM filex-service.exe'
  Pop $1
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; If the user previously enabled FileXIndexService and it is stopped after an upgrade, start it again.
  nsExec::Exec '"$SYSDIR\sc.exe" query FileXIndexService'
  Pop $0
  ${If} $0 == 0
    nsExec::Exec '"$SYSDIR\cmd.exe" /C sc.exe query FileXIndexService | findstr /I "RUNNING START_PENDING"'
    Pop $1
    ${If} $1 != 0
      nsExec::Exec '"$SYSDIR\sc.exe" start FileXIndexService'
      Pop $2
      ${If} $2 == 5
        ExecShellWait "runas" "$SYSDIR\sc.exe" 'start FileXIndexService' SW_HIDE
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; On auto-update ($UpdateMode == 1), only stop FileXIndexService so the binary can be replaced.
  ; On real uninstall ($UpdateMode != 1), stop AND permanently delete FileXIndexService (zero system trace).
  nsExec::Exec '"$SYSDIR\sc.exe" query FileXIndexService'
  Pop $0
  ${If} $0 == 0
    ${If} $UpdateMode == 1
      nsExec::Exec '"$SYSDIR\cmd.exe" /C sc.exe query FileXIndexService | findstr /I "RUNNING START_PENDING"'
      Pop $1
      ${If} $1 == 0
        nsExec::Exec '"$SYSDIR\sc.exe" stop FileXIndexService'
        Pop $2
        ${If} $2 == 5
          ExecShellWait "runas" "$SYSDIR\cmd.exe" '/C sc.exe stop FileXIndexService >nul 2>&1 & timeout /t 1 /nobreak >nul' SW_HIDE
        ${EndIf}
        Sleep 600
      ${EndIf}
    ${Else}
      nsExec::Exec '"$SYSDIR\sc.exe" stop FileXIndexService'
      Pop $1
      Sleep 600
      nsExec::Exec '"$SYSDIR\sc.exe" delete FileXIndexService'
      Pop $2
      nsExec::Exec '"$SYSDIR\sc.exe" query FileXIndexService'
      Pop $3
      ${If} $3 == 0
        ExecShellWait "runas" "$SYSDIR\cmd.exe" '/C sc.exe stop FileXIndexService >nul 2>&1 & timeout /t 1 /nobreak >nul & sc.exe delete FileXIndexService >nul 2>&1' SW_HIDE
        Sleep 600
      ${EndIf}
    ${EndIf}
  ${EndIf}
  nsExec::Exec '"$SYSDIR\taskkill.exe" /F /IM filex-service.exe'
  Pop $1
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Zero-trace uninstall: on real uninstall ($UpdateMode != 1), unconditionally remove all FileX
  ; configuration, frecency, WebView2 cache, and temp files so zero disk residue remains.
  ; During auto-update ($UpdateMode == 1), user configuration is preserved.
  ${If} $UpdateMode != 1
    SetShellVarContext current
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "FileX"
    RmDir /r "$APPDATA\FileX"
    RmDir /r "$LOCALAPPDATA\FileX"
    RmDir /r "$APPDATA\com.filex.desktop"
    RmDir /r "$LOCALAPPDATA\com.filex.desktop"
    Delete "$TEMP\filex-*.json"
  ${EndIf}
!macroend
