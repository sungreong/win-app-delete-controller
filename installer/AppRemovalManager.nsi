Unicode true

!include "MUI2.nsh"
!include "nsDialogs.nsh"
!include "LogicLib.nsh"
!include "WordFunc.nsh"

!ifndef APP_VERSION
  !error "Build with build-setup.ps1 so the installer matches Cargo.toml."
!endif
!ifndef APP_FILE_VERSION
  !define APP_FILE_VERSION "${APP_VERSION}.0"
!endif
!ifndef SETUP_OUTPUT
  !define SETUP_OUTPUT "..\dist\AppRemovalManagerSetup-v${APP_VERSION}.exe"
!endif
!ifndef APP_SIZE_KB
  !define APP_SIZE_KB 0
!endif

!define APP_NAME "앱 제거 관리자"
!define APP_EXE "app_removal_manager.exe"
!define APP_PUBLISHER "sungreong"
!define APP_REG_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\AppRemovalManager"

Name "${APP_NAME}"
Caption "${APP_NAME} v${APP_VERSION} 설치"
UninstallCaption "${APP_NAME} v${APP_VERSION} 제거"
OutFile "${SETUP_OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\AppRemovalManager"
InstallDirRegKey HKCU "${APP_REG_KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 32
ManifestDPIAware true
BrandingText "${APP_NAME}  v${APP_VERSION}"
AllowSkipFiles off
ShowInstDetails nevershow
Var CurrentVersion
Var CurrentLabel
Var ActionName
Var StatusLabel
Var NextButton
Var Locked
Var StagedFile
Var SetupMutex

Icon "..\assets\app_icon.ico"
UninstallIcon "..\assets\app_icon.ico"

VIProductVersion "${APP_FILE_VERSION}"
VIAddVersionKey /LANG=1042 "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=1042 "ProductVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=1042 "FileDescription" "${APP_NAME} v${APP_VERSION} 설치 프로그램"
VIAddVersionKey /LANG=1042 "FileVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=1042 "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey /LANG=1042 "LegalCopyright" "Copyright (c) 2026 ${APP_PUBLISHER}"

!define MUI_ICON "..\assets\app_icon.ico"
!define MUI_UNICON "..\assets\app_icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "${APP_NAME} v${APP_VERSION} 실행"
!define MUI_FINISHPAGE_TITLE "$ActionName 완료"
!define MUI_FINISHPAGE_TEXT "${APP_NAME} v${APP_VERSION}을 사용할 수 있습니다.$\r$\n$\r$\n설치 위치$\r$\n$INSTDIR"

Page custom ShowOverview LeaveOverview
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipUpdateDirectory
!define MUI_PAGE_HEADER_TEXT "설치 위치 선택"
!define MUI_PAGE_HEADER_SUBTEXT "${APP_NAME} v${APP_VERSION}을 설치할 폴더를 선택하세요."
!define MUI_DIRECTORYPAGE_TEXT_TOP "현재 사용자 계정에 설치합니다. 기본 폴더를 사용하거나 다른 폴더를 선택하세요."
!insertmacro MUI_PAGE_DIRECTORY
!define MUI_PAGE_HEADER_TEXT "$ActionName 중"
!define MUI_PAGE_HEADER_SUBTEXT "${APP_NAME} v${APP_VERSION} 파일을 준비하고 있습니다."
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "Korean"

Function .onInit
  SetShellVarContext current
  SetRegView 64
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\AppRemovalManagerSetup") p .s ?e'
  Pop $0
  Pop $SetupMutex
  ${If} $0 == 183
    MessageBox MB_OK|MB_ICONINFORMATION "이미 열려 있는 설치 창에서 계속하세요." /SD IDOK
    SetErrorLevel 1618
    Quit
  ${EndIf}
  StrCpy $ActionName "설치"
  StrCpy $CurrentLabel "설치되지 않음"
  ReadRegStr $0 HKCU "${APP_REG_KEY}" "InstallLocation"
  ${If} $0 != ""
  ${AndIf} ${FileExists} "$0\${APP_EXE}"
    StrCpy $INSTDIR $0
    ReadRegStr $CurrentVersion HKCU "${APP_REG_KEY}" "DisplayVersion"
    StrCpy $CurrentLabel "버전 정보 없음"
    StrCpy $ActionName "업데이트"
    ${If} $CurrentVersion != ""
      StrCpy $CurrentLabel "v$CurrentVersion"
      ${VersionCompare} "$CurrentVersion" "${APP_VERSION}" $1
      ${If} $1 == 0
        StrCpy $ActionName "재설치"
      ${ElseIf} $1 == 1
        MessageBox MB_OK|MB_ICONEXCLAMATION "더 최신 버전인 v$CurrentVersion이 설치되어 있습니다.$\r$\n이 설치 파일(v${APP_VERSION})로는 이전 버전을 덮어쓰지 않습니다." /SD IDOK
        SetErrorLevel 1638
        Quit
      ${EndIf}
    ${EndIf}
  ${EndIf}
FunctionEnd

; OPEN_EXISTING with no sharing tests the exact destination without truncating it.
!macro CheckDestination PREFIX
Function ${PREFIX}CheckDestination
  StrCpy $Locked 0
  IfFileExists "$INSTDIR\${APP_EXE}" 0 done
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\${APP_EXE}", i 0x40000000, i 0, p 0, i 3, i 0, p 0) p .r0'
  ${If} $0 == -1
    StrCpy $Locked 1
  ${Else}
    System::Call 'kernel32::CloseHandle(p r0)'
  ${EndIf}
  done:
FunctionEnd
!macroend
!insertmacro CheckDestination ""
!insertmacro CheckDestination "un."

Function RefreshStatus
  Call CheckDestination
  ${If} $Locked == 1
    SetCtlColors $StatusLabel 984500 transparent
    ${NSD_SetText} $StatusLabel "앱이 열려 있거나 파일에 쓸 수 없습니다.$\r$\n앱을 종료하면 자동으로 다시 확인합니다. 계속되면 폴더 권한을 확인하세요."
    EnableWindow $NextButton 0
  ${Else}
    SetCtlColors $StatusLabel 146449 transparent
    ${NSD_SetText} $StatusLabel "$ActionName 준비가 끝났습니다.$\r$\n기존 설정과 정리 백업은 그대로 유지됩니다."
    EnableWindow $NextButton 1
  ${EndIf}
FunctionEnd

Function ShowOverview
  !insertmacro MUI_HEADER_TEXT "${APP_NAME} v${APP_VERSION} $ActionName" "현재 사용자 계정에 적용할 내용을 확인하세요."
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  GetDlgItem $NextButton $HWNDPARENT 1
  ${If} $ActionName != "설치"
    ${NSD_SetText} $NextButton "$ActionName"
  ${EndIf}
  CreateFont $1 "맑은 고딕" 13 700
  ${NSD_CreateLabel} 4u 7u 130u 11u "현재 버전"
  Pop $0
  ${NSD_CreateLabel} 4u 21u 130u 22u "$CurrentLabel"
  Pop $0
  SendMessage $0 ${WM_SETFONT} $1 1
  ${NSD_CreateLabel} 155u 7u 135u 11u "설치할 버전"
  Pop $0
  ${NSD_CreateLabel} 155u 21u 135u 22u "v${APP_VERSION}"
  Pop $0
  SendMessage $0 ${WM_SETFONT} $1 1
  SetCtlColors $0 165BA8 transparent
  ${NSD_CreateLabel} 4u 49u 285u 11u "설치 위치"
  Pop $0
  ${NSD_CreateLabel} 4u 63u 285u 28u "$INSTDIR"
  Pop $0
  ${NSD_CreateLabel} 4u 101u 285u 36u ""
  Pop $StatusLabel
  Call RefreshStatus
  ${NSD_CreateTimer} RefreshStatus 1000
  nsDialogs::Show
  ${NSD_KillTimer} RefreshStatus
  System::Call 'gdi32::DeleteObject(p r1)'
FunctionEnd

Function LeaveOverview
  Call CheckDestination
  ${If} $Locked == 1
    Abort
  ${EndIf}
FunctionEnd

Function SkipUpdateDirectory
  ${If} $ActionName != "설치"
    Abort
  ${EndIf}
FunctionEnd

Section "앱 제거 관리자" SEC_APP
  SectionIn RO
  SetShellVarContext current
  SetRegView 64
  retry_lock:
  Call CheckDestination
  ${If} $Locked == 1
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "앱을 종료한 뒤 다시 시도하세요.$\r$\n계속되면 설치 폴더의 쓰기 권한을 확인하세요.$\r$\n$INSTDIR" /SD IDCANCEL IDRETRY retry_lock
    SetErrorLevel 32
    Quit
  ${EndIf}
  ; Extract alongside the installed file. Never truncate a working copy.
  ClearErrors
  SetOutPath "$INSTDIR"
  IfErrors write_error
  GetTempFileName $StagedFile "$INSTDIR"
  IfErrors write_error
  SetOverwrite on
  File "/oname=$StagedFile" "..\target\release\app_removal_manager.exe"
  IfErrors write_error
  retry_replace:
  System::Call 'kernel32::MoveFileExW(w "$StagedFile", w "$INSTDIR\${APP_EXE}", i 9) i .r0'
  IntCmp $0 1 app_file_ready
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "기존 파일을 교체하지 못했습니다.$\r$\n앱을 종료하고 설치 폴더 권한을 확인한 뒤 다시 시도하세요.$\r$\n$INSTDIR" /SD IDCANCEL IDRETRY retry_replace
  Delete "$StagedFile"
  SetErrorLevel 32
  Quit
  write_error:
    MessageBox MB_ICONSTOP|MB_OK "설치 파일을 준비하지 못했습니다.$\r$\n폴더 권한과 남은 디스크 공간을 확인하세요.$\r$\n$INSTDIR" /SD IDOK
    SetErrorLevel 5
    Quit
  app_file_ready:
  ClearErrors
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfErrors write_error

  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME} 제거.lnk" "$INSTDIR\Uninstall.exe"
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0

  WriteRegStr HKCU "${APP_REG_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${APP_REG_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${APP_REG_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${APP_REG_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "${APP_REG_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${APP_REG_KEY}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
  WriteRegStr HKCU "${APP_REG_KEY}" "QuietUninstallString" '$\"$INSTDIR\Uninstall.exe$\" /S'
  WriteRegDWORD HKCU "${APP_REG_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${APP_REG_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${APP_REG_KEY}" "EstimatedSize" ${APP_SIZE_KB}
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  SetRegView 64

  retry_delete:
  Call un.CheckDestination
  StrCmp $Locked 1 delete_error
  ClearErrors
  Delete "$INSTDIR\${APP_EXE}"
  IfErrors 0 delete_ok
  delete_error:
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "앱을 종료하고 설치 폴더의 권한을 확인한 뒤 다시 시도하세요." /SD IDCANCEL IDRETRY retry_delete
    SetErrorLevel 32
    Quit
  delete_ok:

  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME} 제거.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${APP_REG_KEY}"
SectionEnd
