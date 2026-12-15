Unicode true
!include "MUI2.nsh"

Name "Forward It"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Forward It"
InstallDirRegKey HKCU "Software\Forward It" "Directory"
RequestExecutionLevel user
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "Install"
  SetRegView 64
  SetShellVarContext current
  ReadRegStr $1 HKLM "Software\Forward It" "Directory"
  StrCmp $1 "" +3
  MessageBox MB_OK|MB_ICONSTOP "Uninstall the previous all-users version of Forward It in Windows Settings first. This requires admin approval once. Your pairing and forwards will be preserved." /SD IDOK
  Abort
  IfFileExists "$INSTDIR\forwarditd.exe" 0 copyFiles
  ExecWait '"$INSTDIR\forwarditd.exe" agent service-suspend' $0
  StrCmp $0 0 copyFiles
  Abort "Forward It could not stop its service for the update."
copyFiles:
  SetOutPath "$INSTDIR"
  File "${PAYLOAD}\Forward It.exe"
  File "${PAYLOAD}\forwarditd.exe"
  File "${PAYLOAD}\frpc.exe"
  File "${PAYLOAD}\LICENSE-frp"
  File "${PAYLOAD}\README.md"
  File /r "${PAYLOAD}\relay-payload"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Forward It.lnk" "$INSTDIR\Forward It.exe"
  WriteRegStr HKCU "Software\Forward It" "Directory" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForwardIt" "DisplayName" "Forward It"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForwardIt" "DisplayVersion" "0.5.1"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForwardIt" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForwardIt" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForwardIt" "NoRepair" 1
  ExecWait '"$INSTDIR\forwarditd.exe" agent service-resume' $0
  StrCmp $0 0 +2
  DetailPrint "Open Forward It to restart the service."
SectionEnd

Section "Uninstall"
  SetRegView 64
  SetShellVarContext current
  ExecWait '"$INSTDIR\forwarditd.exe" agent service-uninstall' $0
  StrCmp $0 0 +2
  Abort "Forward It could not stop and remove its service."
  Delete "$SMPROGRAMS\Forward It.lnk"
  Delete "$INSTDIR\Forward It.exe"
  Delete "$INSTDIR\forwarditd.exe"
  Delete "$INSTDIR\frpc.exe"
  Delete "$INSTDIR\LICENSE-frp"
  Delete "$INSTDIR\README.md"
  RMDir /r "$INSTDIR\relay-payload"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForwardIt"
  DeleteRegKey HKCU "Software\Forward It"
SectionEnd
