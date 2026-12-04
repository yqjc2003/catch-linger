!macro NSIS_HOOK_POSTINSTALL
  CopyFiles /SILENT "$INSTDIR\catchlinger-desktop.exe" "$INSTDIR\cl-native.exe"
  FileOpen $0 "$INSTDIR\catchlinger-native.json" w
  FileWrite $0 '{"name":"tech.sxyicheng.catchlinger","description":"CatchLinger native capture","path":"cl-native.exe","type":"stdio","allowed_origins":["chrome-extension://mfhkgglnbedlpdbiffbbcoohhfmnmplm/"]}'
  FileClose $0
  WriteRegStr HKCU "Software\Google\Chrome\NativeMessagingHosts\tech.sxyicheng.catchlinger" "" "$INSTDIR\catchlinger-native.json"
  WriteRegStr HKCU "Software\Microsoft\Edge\NativeMessagingHosts\tech.sxyicheng.catchlinger" "" "$INSTDIR\catchlinger-native.json"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegKey HKCU "Software\Google\Chrome\NativeMessagingHosts\tech.sxyicheng.catchlinger"
  DeleteRegKey HKCU "Software\Microsoft\Edge\NativeMessagingHosts\tech.sxyicheng.catchlinger"
  Delete "$INSTDIR\catchlinger-native.json"
  Delete "$INSTDIR\cl-native.exe"
!macroend
