Unicode true
!include "nsDialogs.nsh"
!include "LogicLib.nsh"
!include "WinVer.nsh"
!include "x64.nsh"
!addplugindir /x86-unicode "${STYLEDIR}"

!define VERSION "0.4.2"
!define BG "1B1A17"
!define FG "F3F0E9"
!define MUTED "A49D91"
!define ACCENT "C6D2E5"
!ifndef PAYLOAD
!error "Use scripts/build_windows_installer.py"
!endif
!ifndef OUTPUT
!error "Output required"
!endif
!ifndef INVENTORY
!error "Inventory required"
!endif
!ifdef QA
!define FOLDER "SendNear-Installer-QA"
!define PRODUCT "SendNear Installer QA"
!else
!define FOLDER "SendNear"
!define PRODUCT "SendNear"
!endif
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${FOLDER}"
!define MARKER ".sendnear-owned-0.4.1"

Name "${PRODUCT}"
Caption "SendNear Setup"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\${FOLDER}"
RequestExecutionLevel user
!ifdef QA
SetCompressor zlib
!else
SetCompressor /SOLID lzma
SetCompressorDictSize 32
!endif
SetOverwrite on
CRCCheck force
XPStyle on
ManifestDPIAware true
SetFont "Segoe UI" 10
Icon "${PAYLOAD}\Assets\SendNear.ico"
UninstallIcon "${PAYLOAD}\Assets\SendNear.ico"
BrandingText " "
AutoCloseWindow true
CompletedText "SendNear is installed."
ShowInstDetails nevershow
ShowUninstDetails nevershow
InstallColors "${FG}" "${BG}"
InstProgressFlags smooth colored
VIProductVersion "0.4.2.0"
VIAddVersionKey "ProductName" "SendNear"
VIAddVersionKey "ProductVersion" "0.4.2"
VIAddVersionKey "FileVersion" "0.4.2.0"
VIAddVersionKey "FileDescription" "SendNear setup"
VIAddVersionKey "CompanyName" "SendNear"
VIAddVersionKey "LegalCopyright" "Copyright 2026 SendNear"
Var Dialog
Var HeadFont
Var IconHandle
Var LockHandle
Var MarkerHandle
Var Installed

Page custom Intro
Page instfiles "" ShowProgress
Page custom Complete OpenApp
UninstPage custom un.Intro
UninstPage instfiles "" un.ShowProgress

!include "${INVENTORY}"

!macro GuardFunctions PREFIX
Function ${PREFIX}CheckPath
  Pop $0
  System::Call 'kernel32::GetFileAttributesW(w r0) i.r1'
  ${If} $1 != -1
    IntOp $1 $1 & 0x400
    ${If} $1 != 0
      SetErrorLevel 3
      MessageBox MB_ICONSTOP|MB_OK "Setup found a linked file or folder. Setup cannot continue." /SD IDOK
      Abort
    ${EndIf}
  ${EndIf}
FunctionEnd
Function ${PREFIX}Guard
  Push "$LOCALAPPDATA"
  Call ${PREFIX}CheckPath
  Push "$LOCALAPPDATA\Programs"
  Call ${PREFIX}CheckPath
  Push "$INSTDIR"
  Call ${PREFIX}CheckPath
  Push "$INSTDIR\${MARKER}"
  Call ${PREFIX}CheckPath
  Push "$INSTDIR\Uninstall.exe"
  Call ${PREFIX}CheckPath
  !insertmacro CheckInventory "${PREFIX}"
  IfFileExists "$INSTDIR\SendNear.exe" 0 ready
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\SendNear.exe", i 0x40000000, i 0, p 0, i 3, i 0, p 0) p.r0'
  ${If} $0 == -1
    SetErrorLevel 4
    MessageBox MB_ICONEXCLAMATION|MB_OK "Close SendNear completely, including its notification-area icon, then run setup again." /SD IDOK
    Abort
  ${EndIf}
  System::Call 'kernel32::CloseHandle(p r0)'
  ready:
FunctionEnd
Function ${PREFIX}Lock
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\${FOLDER}-Setup") p.r0 ?e'
  Pop $1
  StrCpy $LockHandle $0
  ${If} $0 == 0
  ${OrIf} $1 == 183
    SetErrorLevel 6
    MessageBox MB_ICONSTOP|MB_OK "Another setup is already running." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd
!macroend
!insertmacro GuardFunctions ""
!insertmacro GuardFunctions "un."

Function .onInit
  SetShellVarContext current
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\${FOLDER}"
  StrCpy $Installed 0
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    SetErrorLevel 5
    MessageBox MB_ICONSTOP "SendNear requires 64-bit Windows 10 or Windows 11." /SD IDOK
    Abort
  ${EndIf}
  Call Lock
  Call Guard
  IfFileExists "$INSTDIR\*.*" 0 allowed
  IfFileExists "$INSTDIR\${MARKER}" repair
  SetErrorLevel 2
  MessageBox MB_ICONSTOP "This folder belongs to another installation. Setup will not overwrite it." /SD IDOK
  Abort
  repair:
  StrCpy $Installed 1
  allowed:
FunctionEnd

Function un.onInit
  SetShellVarContext current
  StrCmp $INSTDIR "$LOCALAPPDATA\Programs\${FOLDER}" 0 denied
  IfFileExists "$INSTDIR\${MARKER}" 0 denied
  Call un.Lock
  Call un.Guard
  Return
  denied:
  SetErrorLevel 2
  Abort
FunctionEnd

!macro PageStart NEXT
  nsDialogs::Create 1018
  Pop $Dialog
  ${If} $Dialog == error
    Abort
  ${EndIf}
  SetCtlColors $Dialog "${FG}" "${BG}"
  SetCtlColors $HWNDPARENT "${FG}" "${BG}"
  GetDlgItem $0 $HWNDPARENT 1256
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:${NEXT}"
  GetDlgItem $0 $HWNDPARENT 3
  ShowWindow $0 ${SW_HIDE}
  CreateFont $HeadFont "Segoe UI" 20 600
!macroend
!macro Label X Y W H VALUE COLOR
  ${NSD_CreateLabel} ${X} ${Y} ${W} ${H} "${VALUE}"
  Pop $0
  SetCtlColors $0 "${COLOR}" "${BG}"
!macroend
!macro Head VALUE
  ${NSD_CreateIcon} 12u 8u 25u 25u ""
  Pop $0
  ${NSD_SetIconFromInstaller} $0 $IconHandle
  !insertmacro Label 42u 8u 83% 24u "${VALUE}" "${FG}"
  SendMessage $0 ${WM_SETFONT} $HeadFont 1
!macroend

Function Intro
  !insertmacro PageStart "Install"
  ${If} $Installed == 1
    GetDlgItem $0 $HWNDPARENT 1
    SendMessage $0 ${WM_SETTEXT} 0 "STR:Repair"
  ${EndIf}
  !insertmacro Head "SendNear"
  !insertmacro Label 12u 40u 92% 16u "Share files with nearby devices." "${MUTED}"
  !insertmacro Label 12u 62u 92% 16u "Windows x64  /  0.4.2" "${MUTED}"
  SendNearStyle::Apply /NOUNLOAD
  nsDialogs::Show
  ${NSD_FreeIcon} $IconHandle
  System::Call 'gdi32::DeleteObject(p $HeadFont)'
FunctionEnd
Function ShowProgress
  SetCtlColors $HWNDPARENT "${FG}" "${BG}"
  GetDlgItem $0 $HWNDPARENT 1256
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:Installing..."
  SendNearStyle::Apply /NOUNLOAD
FunctionEnd
Function Complete
  !insertmacro PageStart "Open SendNear"
  !insertmacro Head "Installed"
  !insertmacro Label 12u 40u 92% 16u "Open SendNear to start sharing." "${MUTED}"
  GetDlgItem $0 $HWNDPARENT 2
  SendMessage $0 ${WM_SETTEXT} 0 "STR:Close"
  SendNearStyle::Apply /NOUNLOAD
  nsDialogs::Show
  ${NSD_FreeIcon} $IconHandle
  System::Call 'gdi32::DeleteObject(p $HeadFont)'
FunctionEnd
Function OpenApp
!ifndef QA
  StrCpy $0 0
  SendNearStyle::ShouldLaunch /NOUNLOAD
  Pop $0
  ${If} $0 == 1
    ExecShell "open" "$INSTDIR\SendNear.exe"
  ${EndIf}
!endif
FunctionEnd
Function un.Intro
  !insertmacro PageStart "Uninstall"
  !insertmacro Head "Remove SendNear?"
  !insertmacro Label 12u 40u 92% 16u "Received files and preferences are kept." "${MUTED}"
  SendNearStyle::ApplyUninstall /NOUNLOAD
  nsDialogs::Show
  ${NSD_FreeIcon} $IconHandle
  System::Call 'gdi32::DeleteObject(p $HeadFont)'
FunctionEnd
Function un.ShowProgress
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:Installing..."
  SendNearStyle::ApplyUninstall /NOUNLOAD
FunctionEnd
Section "SendNear"
  Call Guard
  SetOutPath "$INSTDIR"
  ClearErrors
  SetDetailsPrint textonly
  DetailPrint "Installing SendNear..."
  SetDetailsPrint none
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfErrors failed
  FileOpen $MarkerHandle "$INSTDIR\${MARKER}" w
  IfErrors failed
  FileWrite $MarkerHandle "SendNear 0.4.2$\r$\n"
  FileClose $MarkerHandle
  IfErrors failed
  SetDetailsPrint none
  !insertmacro InstallInventory
  IfErrors failed
  SetOutPath "$INSTDIR"
  CreateDirectory "$SMPROGRAMS\${FOLDER}"
  CreateShortCut "$SMPROGRAMS\${FOLDER}\${PRODUCT}.lnk" "$INSTDIR\SendNear.exe" "" "$INSTDIR\Assets\SendNear.ico"
  IfErrors failed
  WriteRegStr HKCU "${KEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "Publisher" "SendNear"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\Assets\SendNear.ico"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" ${ESTIMATED_KIB}
  IfErrors failed
  SendMessage $HWNDPARENT 0x8029 100 0
  Goto finished
  failed:
    SetErrorLevel 7
    Abort "Setup could not finish. Run setup again or use the included uninstaller."
  finished:
SectionEnd

Section "Uninstall"
  SetOutPath "$TEMP"
  Call un.Guard
  ClearErrors
  !insertmacro RemoveInventory
  IfErrors removeFailed
  !insertmacro RemoveDirectories
  ; Remove only integration values pointing to this exact installation.
!ifndef QA
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SendNear"
  StrCmp $0 '"$INSTDIR\SendNear.exe"' 0 +2
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SendNear"
  ReadRegStr $0 HKCU "Software\Classes\*\shell\SendNear\command" ""
  StrCmp $0 '"$INSTDIR\SendNear.exe" --select "%1"' 0 +2
  DeleteRegKey HKCU "Software\Classes\*\shell\SendNear"
!endif
  Delete "$SMPROGRAMS\${FOLDER}\${PRODUCT}.lnk"
  RMDir "$SMPROGRAMS\${FOLDER}"
  DeleteRegKey HKCU "${KEY}"
  Delete "$INSTDIR\${MARKER}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  ; Keep the same native progress page; no second completion dialog.
  IfSilent removed
  SendMessage $HWNDPARENT 0x8029 100 0
  ; Success has already been committed. Exit explicitly after acknowledgement.
  Sleep 650
  SetErrorLevel 0
  Quit
  removeFailed:
    SetErrorLevel 8
    Abort "Some application files could not be removed. Close SendNear and retry."
  removed:
SectionEnd
