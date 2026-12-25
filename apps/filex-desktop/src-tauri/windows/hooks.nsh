!macro NSIS_HOOK_POSTUNINSTALL
  ; Only remove FileX user config & frecency data on real uninstall (not auto-update) when user checks "Delete application data"
  ${If} $UpdateMode != 1
    ${If} $DeleteAppDataCheckboxState == 1
      SetShellVarContext current
      RmDir /r "$APPDATA\FileX"
      RmDir /r "$LOCALAPPDATA\FileX"
    ${EndIf}
  ${EndIf}
!macroend
