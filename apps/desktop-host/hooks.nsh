; Tauri already calls CheckIfAppIsRunning immediately after PREINSTALL.
; perMachine supplies an admin token for ExecWait.
!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  ${If} $UpdateMode != 1
    IfFileExists "$PROGRAMFILES64\Chak AirDrop\chak-air.exe" 0 air_done
    Push $0
    ClearErrors
    ExecWait '"$PROGRAMFILES64\Chak AirDrop\chak-air.exe" remove' $0
    IfErrors air_failed
    StrCmp $0 0 air_ok
    air_failed:
      Pop $0
      MessageBox MB_ICONSTOP|MB_OK "Chak AirDrop removal failed. Restore Wi-Fi and retry." /SD IDOK
      Abort
    air_ok:
      Pop $0
    air_done:
  ${EndIf}
!macroend
