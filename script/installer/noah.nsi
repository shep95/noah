; noah — Windows installer (NSIS). Per-user install: no admin prompt, like the
; Cursor / VS Code user installers. Double-click -> installs -> launches.
;
; Build (from Linux or Windows):
;   makensis -DVERSION=0.1.0 -DSTAGE=<dir with noah.exe> -DOUTFILE=<out.exe> script/installer/noah.nsi
; Add -DSIGN_FILE=<script> to have `<script> <file>` sign the uninstaller before
; it is packed and the installer once it is written (NSIS 3.08+).

Target amd64-unicode
SetCompressor /SOLID lzma

!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!ifndef STAGE
  !error "STAGE (directory containing noah.exe) must be defined"
!endif
!ifndef OUTFILE
  !define OUTFILE "noah-windows-x86_64.exe"
!endif

!ifdef SIGN_FILE
  !if ${NSIS_PACKEDVERSION} < 0x03008000
    !error "signing the uninstaller needs NSIS 3.08 or newer (!uninstfinalize)"
  !endif
  !finalize '"${SIGN_FILE}" "%1"' = 0
  !uninstfinalize '"${SIGN_FILE}" "%1"' = 0
!endif

!define APPNAME "noah"
!define PUBLISHER "#houseofasher"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPNAME}"

Name "${APPNAME}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${APPNAME}"
InstallDirRegKey HKCU "${UNINSTKEY}" "InstallLocation"
RequestExecutionLevel user
BrandingText "${PUBLISHER}"
ShowInstDetails nevershow
ShowUninstDetails nevershow

!include "MUI2.nsh"
!include "FileFunc.nsh"

!define MUI_ICON "noah.ico"
!define MUI_UNICON "noah.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\noah.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch noah"
!define MUI_FINISHPAGE_TITLE "noah is installed"
!define MUI_FINISHPAGE_TEXT "noah is in your Start menu."

!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_PAGE_HEADER_TEXT "Choose options"
!define MUI_PAGE_HEADER_SUBTEXT "All of these can be changed later by running the installer again."
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APPNAME}"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "FileDescription" "${APPNAME} installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GPL-3.0 / Apache-2.0"

Section "noah (required)" SecMain
  SectionIn RO
  ; noah's own updater runs this with /S /UPDATE while noah is open: it has
  ; already moved its running files aside, so noah must not be closed, and the
  ; shortcuts the person arranged are left alone.
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R1
  IfErrors 0 updating
    Call CloseRunningNoah
  updating:

  SetOutPath "$INSTDIR"
  ; Earlier releases named the command-line tool bin\zed.exe, which shadowed a
  ; real Zed install on PATH.
  Delete "$INSTDIR\bin\zed.exe"
  File /r "${STAGE}\*.*"
  File "noah.ico"

  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R1
  IfErrors 0 shortcuts_done
    CreateShortCut "$SMPROGRAMS\${APPNAME}.lnk" "$INSTDIR\noah.exe" "" "$INSTDIR\noah.ico" 0
  shortcuts_done:

  WriteUninstaller "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${APPNAME}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\noah.ico"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  ; Shown in Settings > Apps, in KB.
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" "$0"
SectionEnd

; Optional parts, chosen on the options page. An update (/UPDATE) keeps
; whatever the person chose before, because it doesn't touch these.

Section "Desktop shortcut" SecDesktop
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R1
  IfErrors 0 +2
    CreateShortCut "$DESKTOP\${APPNAME}.lnk" "$INSTDIR\noah.exe" "" "$INSTDIR\noah.ico" 0
SectionEnd

Section "Add noah to PATH (type noah . in a terminal)" SecPath
  ReadRegStr $0 HKCU "Environment" "Path"
  StrCpy $1 "$INSTDIR\bin"
  ; Already there: nothing to do.
  Push $0
  Push $1
  Call StrContains
  Pop $2
  StrCmp $2 "" 0 path_done
    StrCmp $0 "" 0 +3
      WriteRegExpandStr HKCU "Environment" "Path" "$1"
      Goto path_broadcast
    WriteRegExpandStr HKCU "Environment" "Path" "$0;$1"
  path_broadcast:
    SendMessage ${HWND_BROADCAST} ${WM_WININICHANGE} 0 "STR:Environment" /TIMEOUT=2000
  path_done:
  WriteRegDWORD HKCU "${UNINSTKEY}" "AddedToPath" 1
SectionEnd

Section "Open with noah in File Explorer" SecExplorer
  WriteRegStr HKCU "Software\Classes\*\shell\noah" "" "Open with noah"
  WriteRegStr HKCU "Software\Classes\*\shell\noah" "Icon" "$INSTDIR\noah.exe"
  WriteRegStr HKCU "Software\Classes\*\shell\noah\command" "" '"$INSTDIR\noah.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Directory\shell\noah" "" "Open with noah"
  WriteRegStr HKCU "Software\Classes\Directory\shell\noah" "Icon" "$INSTDIR\noah.exe"
  WriteRegStr HKCU "Software\Classes\Directory\shell\noah\command" "" '"$INSTDIR\noah.exe" "%V"'
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\noah" "" "Open with noah"
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\noah" "Icon" "$INSTDIR\noah.exe"
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\noah\command" "" '"$INSTDIR\noah.exe" "%V"'
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "A noah shortcut on your desktop. The Start menu shortcut is always added."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecPath} "Lets you open a folder from any terminal with: noah ."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecExplorer} "Adds Open with noah when you right-click a file or folder."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; Closes the noah in this install folder, after asking, so unsaved work isn't
; lost without warning. Other programs that happen to share a name are left
; alone: only processes whose file is inside $INSTDIR are stopped.
Function CloseRunningNoah
  IfFileExists "$INSTDIR\noah.exe" 0 close_done
  ; A running program's file can't be opened for writing.
  ClearErrors
  FileOpen $9 "$INSTDIR\noah.exe" a
  IfErrors running
  FileClose $9
  Goto close_done
  running:
    MessageBox MB_OKCANCEL|MB_ICONINFORMATION "noah is open. Save your work, then click OK to close it and continue." /SD IDOK IDOK close_now
    Abort
  close_now:
    nsExec::Exec `powershell -NoProfile -NonInteractive -Command "Get-Process noah,agent-browser -ErrorAction SilentlyContinue | Where-Object { $$_.Path -like '$INSTDIR\*' } | Stop-Process -Force"`
    Sleep 1000
  close_done:
FunctionEnd

; Pushes "" when the second string isn't inside the first, else the second.
Function StrContains
  Exch $R1 ; needle
  Exch
  Exch $R2 ; haystack
  Push $R3
  Push $R4
  Push $R5
  StrLen $R3 $R1
  StrCpy $R4 0
  loop:
    StrCpy $R5 $R2 $R3 $R4
    StrCmp $R5 $R1 found
    StrCmp $R5 "" notfound
    IntOp $R4 $R4 + 1
    Goto loop
  found:
    StrCpy $R1 $R1
    Goto done
  notfound:
    StrCpy $R1 ""
  done:
  Pop $R5
  Pop $R4
  Pop $R3
  Pop $R2
  Exch $R1
FunctionEnd

Section "Uninstall"
  ; The install path comes from a registry value anyone on the account can
  ; rewrite. Only ever remove a folder that really holds noah.
  IfFileExists "$INSTDIR\noah.exe" +3 0
    MessageBox MB_ICONSTOP "noah was not found in $INSTDIR, so nothing was removed." /SD IDOK
    Abort
  Call un.CloseRunningNoah
  Delete "$SMPROGRAMS\${APPNAME}.lnk"
  Delete "$DESKTOP\${APPNAME}.lnk"
  DeleteRegKey HKCU "Software\Classes\*\shell\noah"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\noah"
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\noah"
  Call un.RemoveFromPath
  RMDir /r "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTKEY}"
  ; Settings, chats, project memory and keys stay unless the person asks.
  ; A silent uninstall (/S) keeps them.
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Also delete your noah settings, chats and notes?$\r$\n$\r$\nChoose No to keep them for a future install." /SD IDNO IDNO keep_data
    RMDir /r "$APPDATA\${APPNAME}"
    RMDir /r "$LOCALAPPDATA\${APPNAME}"
    RMDir /r "$PROFILE\.noah"
  keep_data:
SectionEnd

Function un.CloseRunningNoah
  ClearErrors
  FileOpen $9 "$INSTDIR\noah.exe" a
  IfErrors running
  FileClose $9
  Goto close_done
  running:
    MessageBox MB_OKCANCEL|MB_ICONINFORMATION "noah is open. Save your work, then click OK to close it and uninstall." /SD IDOK IDOK close_now
    Abort
  close_now:
    nsExec::Exec `powershell -NoProfile -NonInteractive -Command "Get-Process noah,agent-browser -ErrorAction SilentlyContinue | Where-Object { $$_.Path -like '$INSTDIR\*' } | Stop-Process -Force"`
    Sleep 1000
  close_done:
FunctionEnd

; Takes "<install>\bin" back out of the user's PATH, leaving every other entry.
Function un.RemoveFromPath
  ReadRegDWORD $0 HKCU "${UNINSTKEY}" "AddedToPath"
  StrCmp $0 "1" 0 remove_done
  ReadRegStr $0 HKCU "Environment" "Path"
  StrCpy $1 "$INSTDIR\bin"
  ; Rebuild the list entry by entry without ours.
  StrCpy $2 ""
  next_entry:
    StrCmp $0 "" rebuilt
    StrCpy $3 0
    find_semicolon:
      StrCpy $4 $0 1 $3
      StrCmp $4 ";" got_entry
      StrCmp $4 "" got_entry
      IntOp $3 $3 + 1
      Goto find_semicolon
    got_entry:
      StrCpy $5 $0 $3
      IntOp $3 $3 + 1
      StrCpy $0 $0 "" $3
      StrCmp $5 $1 next_entry
      StrCmp $5 "" next_entry
      StrCmp $2 "" 0 +3
        StrCpy $2 $5
        Goto next_entry
      StrCpy $2 "$2;$5"
      Goto next_entry
  rebuilt:
  WriteRegExpandStr HKCU "Environment" "Path" "$2"
  SendMessage ${HWND_BROADCAST} ${WM_WININICHANGE} 0 "STR:Environment" /TIMEOUT=2000
  remove_done:
FunctionEnd
