Unicode true
!include "MUI2.nsh"

Name "Forward It"
OutFile "${OUTPUT}"
InstallDir "$PROGRAMFILES64\Forward It"
InstallDirRegKey HKLM "Software\Forward It" "Directory"
RequestExecutionLevel admin
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "Install"
  SetRegView 64
  SetShellVarContext all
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
  WriteRegStr HKLM "Software\Forward It" "Directory" "$INSTDIR"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForwardIt" "DisplayName" "Forward It"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForwardIt" "DisplayVersion" "0.4.1"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForwardIt" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForwardIt" "NoModify" 1
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForwardIt" "NoRepair" 1
  ExecWait '"$INSTDIR\forwarditd.exe" agent service-resume' $0
  StrCmp $0 0 +2
  DetailPrint "Open Forward It to restart the service."
SectionEnd

Section "Uninstall"
  SetRegView 64
  SetShellVarContext all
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
  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForwardIt"
  DeleteRegKey HKLM "Software\Forward It"
SectionEnd
