; Tauri keys NSIS installations by product name. Use the previous per-user
; uninstaller before registering PageHub's shortcuts and native host.
!macro NSIS_HOOK_PREINSTALL
  !insertmacro CheckIfAppIsRunning "$INSTDIR\pagehub-mcp.exe" "PageHub MCP"
  !insertmacro CheckIfAppIsRunning "$INSTDIR\pagehub-native.exe" "PageHub browser capture"
  ReadRegStr $4 HKCU "Software\catchlinger\CatchLinger" ""
  ReadRegStr $5 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CatchLinger" "UninstallString"
  ${If} $4 != ""
  ${AndIf} $5 == '$\"$4\uninstall.exe$\"'
  ${AndIf} ${FileExists} "$4\catchlinger-desktop.exe"
    !insertmacro CheckIfAppIsRunning "$4\catchlinger-desktop.exe" "CatchLinger"
    ClearErrors
    ExecWait '"$4\uninstall.exe" /S _?=$4' $0
    ${If} ${Errors}
    ${OrIf} $0 != 0
    ${OrIf} ${FileExists} "$4\catchlinger-desktop.exe"
      Abort "Could not upgrade CatchLinger. Close it and run the PageHub installer again."
    ${EndIf}
    Delete "$4\uninstall.exe"
    RMDir "$4"
    SetOutPath $INSTDIR
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Retain existing reading positions and preferences in the renamed WebView2 profile.
  ${If} ${FileExists} "$LOCALAPPDATA\tech.sxyicheng.catchlinger\EBWebView\*.*"
  ${AndIfNot} ${FileExists} "$LOCALAPPDATA\tech.sxyicheng.pagehub\EBWebView\*.*"
    CreateDirectory "$LOCALAPPDATA\tech.sxyicheng.pagehub"
    ClearErrors
    Rename "$LOCALAPPDATA\tech.sxyicheng.catchlinger\EBWebView" "$LOCALAPPDATA\tech.sxyicheng.pagehub\EBWebView"
    ${If} ${Errors}
      Abort "Close the running PageHub and MCP processes and retry to migrate reading preferences."
    ${EndIf}
  ${EndIf}
  DeleteRegKey HKCU "Software\Google\Chrome\NativeMessagingHosts\tech.sxyicheng.catchlinger"
  DeleteRegKey HKCU "Software\Microsoft\Edge\NativeMessagingHosts\tech.sxyicheng.catchlinger"
  Delete "$INSTDIR\catchlinger-native.json"
  Delete "$INSTDIR\cl-native.exe"
  ClearErrors
  CopyFiles /SILENT "$INSTDIR\pagehub-desktop.exe" "$INSTDIR\pagehub-native.exe"
  CopyFiles /SILENT "$INSTDIR\pagehub-desktop.exe" "$INSTDIR\pagehub-mcp.exe"
  ${If} ${Errors}
    Abort "Could not install the PageHub MCP or browser capture executable."
  ${EndIf}
  FileOpen $0 "$INSTDIR\pagehub-native.json" w
  FileWrite $0 '{"name":"tech.sxyicheng.pagehub","description":"PageHub native capture","path":"pagehub-native.exe","type":"stdio","allowed_origins":["chrome-extension://mfhkgglnbedlpdbiffbbcoohhfmnmplm/","chrome-extension://iekaipglnbnepjhmjlaloagidmhnlgoe/"]}'
  FileClose $0
  WriteRegStr HKCU "Software\Google\Chrome\NativeMessagingHosts\tech.sxyicheng.pagehub" "" "$INSTDIR\pagehub-native.json"
  WriteRegStr HKCU "Software\Microsoft\Edge\NativeMessagingHosts\tech.sxyicheng.pagehub" "" "$INSTDIR\pagehub-native.json"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegKey HKCU "Software\Google\Chrome\NativeMessagingHosts\tech.sxyicheng.pagehub"
  DeleteRegKey HKCU "Software\Microsoft\Edge\NativeMessagingHosts\tech.sxyicheng.pagehub"
  Delete "$INSTDIR\pagehub-native.json"
  Delete "$INSTDIR\pagehub-native.exe"
  Delete "$INSTDIR\pagehub-mcp.exe"
!macroend
