; Veron Desktop Windows Installer (NSIS Modern UI 2)
; Build with: makensis /DVERSION=0.2.3 packaging/windows/veron.nsi

Unicode True
!include "MUI2.nsh"
!include "FileFunc.nsh"

!ifndef VERSION
  !define VERSION "0.2.3"
!endif

!ifndef BUILD_DIR
  !define BUILD_DIR "..\..\src-tauri\target\release"
!endif

!define APP_NAME "Veron"
!define APP_EXE "veron.exe"
!define PUBLISHER "Veron"
!define WEBSITE "https://github.com/T58574/veron-workspace"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}"

Name "${APP_NAME} ${VERSION}"
OutFile "..\..\dist-installer\Veron-${VERSION}-x64-setup.exe"
InstallDir "$LOCALAPPDATA\${APP_NAME}"
InstallDirRegKey HKCU "Software\${APP_NAME}" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

; Modern UI configuration
!define MUI_ABORTWARNING
!define MUI_ICON "..\..\src-tauri\icon.ico"
!define MUI_UNICON "..\..\src-tauri\icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Launch ${APP_NAME}"
!define MUI_FINISHPAGE_LINK "Visit Veron on GitHub"
!define MUI_FINISHPAGE_LINK_LOCATION "${WEBSITE}"

; Installer pages
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\..\LICENSE"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

; Uninstaller pages
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"

Section "Veron Desktop (required)" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"

  ; Wait briefly for graceful shutdown during in-app silent updates, then force-kill if still running
  Sleep 800
  nsExec::ExecToLog 'taskkill /F /IM "${APP_EXE}"'
  Sleep 400

  File "${BUILD_DIR}\${APP_EXE}"
  File "..\..\src-tauri\icon.ico"

  ; Remember install dir
  WriteRegStr HKCU "Software\${APP_NAME}" "InstallDir" "$INSTDIR"

  ; Create Uninstaller
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Start Menu & Desktop shortcuts
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\icon.ico" 0
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk" "$INSTDIR\Uninstall.exe" "" "$INSTDIR\icon.ico" 0
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\icon.ico" 0

  ; Register in Windows Add/Remove Programs (per-user, no admin required)
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "${WEBSITE}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" "$0"
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
SectionEnd

Section "Start Veron minimized on Windows login" SecAutostart
  SetOutPath "$INSTDIR"
  CreateShortcut "$SMSTARTUP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "--minimized" "$INSTDIR\icon.ico" 0
SectionEnd

!ifdef HAS_BRIDGE
Section "Telegram & VPS Bridge (Linux binaries)" SecBridge
  SetOutPath "$INSTDIR\resources"
  File "..\..\dist-bridge\veron-bridge"
  File "..\..\dist-bridge\veron-mind"
  ; Restore working directory to $INSTDIR so MUI_FINISHPAGE_RUN does not launch
  ; veron.exe with cwd=$INSTDIR\resources.
  SetOutPath "$INSTDIR"
SectionEnd
!endif

; Silent auto-update relaunch hook: when invoked as `Veron-x.y.z-x64-setup.exe /S /RESTART`,
; automatically launch the updated app once installation finishes.
Function .onInstSuccess
  SetOutPath "$INSTDIR"
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/RESTART" $R1
  IfErrors +2
    Exec '"$INSTDIR\${APP_EXE}"'
FunctionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "Install Veron Desktop, Start Menu & Desktop shortcuts, and Uninstaller."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecAutostart} "Launch Veron minimized in the system tray at login so background reverse SSH tunnels stay online."
!ifdef HAS_BRIDGE
  !insertmacro MUI_DESCRIPTION_TEXT ${SecBridge} "Bundle Linux veron-bridge and veron-mind binaries for one-click offline Telegram bot deployment to your VPS."
!endif
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  nsExec::ExecToLog 'taskkill /F /IM "${APP_EXE}"'

  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\icon.ico"
  Delete "$INSTDIR\Uninstall.exe"
  Delete "$INSTDIR\resources\veron-bridge"
  Delete "$INSTDIR\resources\veron-mind"
  RMDir "$INSTDIR\resources"
  RMDir "$INSTDIR"

  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMSTARTUP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\${APP_NAME}"
SectionEnd
