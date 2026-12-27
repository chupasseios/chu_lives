; CHULIVES Windows Installer (NSIS 3+)
; Supports interactive install and silent auto-update (/S /LAUNCH).
; User configuration (%APPDATA%\CHULIVES) is preserved across upgrades and only removed if explicitly chosen.

!include "MUI2.nsh"
!include "FileFunc.nsh"

!ifndef APP_VERSION
  !define APP_VERSION "0.1.0"
!endif

!ifndef BIN_PATH
  !define BIN_PATH "..\target\release\chulives.exe"
!endif

!ifndef ICON_PATH
  !define ICON_PATH "..\assets\icon.ico"
!endif

!ifndef OUT_FILE
  !define OUT_FILE "CHULIVES-Setup-${APP_VERSION}-x64.exe"
!endif

Name "CHULIVES ${APP_VERSION}"
OutFile "${OUT_FILE}"
Unicode True
InstallDir "$LOCALAPPDATA\Programs\CHULIVES"
InstallDirRegKey HKCU "Software\CHULIVES" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define MUI_ICON "${ICON_PATH}"
!define MUI_UNICON "${ICON_PATH}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\chulives.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Iniciar CHULIVES"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "PortugueseBR"

Section "CHULIVES" SecMain
  SectionIn RO

  ; Gracefully wait up to 5 seconds if an existing instance is shutting down for an auto-update
  nsExec::ExecToLog 'taskkill /IM chulives.exe /T'
  Sleep 800

  SetOutPath "$INSTDIR"
  File "/oname=chulives.exe" "${BIN_PATH}"
  File "/oname=icon.ico" "${ICON_PATH}"

  WriteRegStr HKCU "Software\CHULIVES" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\CHULIVES" "Version" "${APP_VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CHULIVES" "DisplayName" "CHULIVES"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CHULIVES" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CHULIVES" "Publisher" "CHULIVES"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CHULIVES" "DisplayIcon" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CHULIVES" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CHULIVES" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CHULIVES" "NoRepair" 1

  CreateDirectory "$SMPROGRAMS\CHULIVES"
  CreateShortcut "$SMPROGRAMS\CHULIVES\CHULIVES.lnk" "$INSTDIR\chulives.exe" "" "$INSTDIR\icon.ico"
  CreateShortcut "$DESKTOP\CHULIVES.lnk" "$INSTDIR\chulives.exe" "" "$INSTDIR\icon.ico"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Relaunch app automatically after silent auto-update when /LAUNCH is passed
  ${GetParameters} $0
  ${GetOptions} $0 "/LAUNCH" $1
  IfErrors skip_launch
    Exec '"$INSTDIR\chulives.exe"'
  skip_launch:
SectionEnd

Section "Uninstall"
  nsExec::ExecToLog 'taskkill /IM chulives.exe /T /F'
  Sleep 500
  Delete "$INSTDIR\chulives.exe"
  Delete "$INSTDIR\icon.ico"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\CHULIVES\CHULIVES.lnk"
  RMDir "$SMPROGRAMS\CHULIVES"
  Delete "$DESKTOP\CHULIVES.lnk"

  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CHULIVES"
  DeleteRegKey HKCU "Software\CHULIVES"
  ; Note: %APPDATA%\CHULIVES settings are preserved on uninstall/reinstall unless manually deleted.
SectionEnd
