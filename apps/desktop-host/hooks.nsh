; Tauri already calls CheckIfAppIsRunning immediately after PREINSTALL.
; perMachine supplies an admin token for ExecWait.
!macro NSIS_HOOK_PREINSTALL
  ; Wait for RunEvent::Exit before Tauri checks for a running instance.
  ${If} $UpdateMode == 1
    Push $0
    Push $1
    ${GetOptions} "$CMDLINE" "/CHAKPID=" $0
    ${If} $0 != ""
      System::Call 'kernel32::OpenProcess(i 0x100000, i 0, i r0) p.r1'
      ${If} $1 != 0
        System::Call 'kernel32::WaitForSingleObject(p r1, i 30000) i.r0'
        System::Call 'kernel32::CloseHandle(p r1)'
        ${If} $0 != 0
          Abort
        ${EndIf}
      ${EndIf}
    ${EndIf}
    Pop $1
    Pop $0
  ${EndIf}
!macroend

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
