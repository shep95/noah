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
BrandingText " "
ShowInstDetails nevershow
ShowUninstDetails nevershow
ManifestDPIAware true
Caption "noah setup"

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "nsDialogs.nsh"
!include "LogicLib.nsh"
!include "WinMessages.nsh"

; noah's own colours, the website's: ink background, warm text, gold accent.
!define COLOR_BG "0B0805"
!define COLOR_SURFACE "1D150C"
!define COLOR_TEXT "ECE2D2"
!define COLOR_SOFT "C2AE92"
!define COLOR_MUTED "8A7860"
; The same colours as COLORREF (0x00BBGGRR) for Windows' own drawing.
!define COLORREF_BG 0x0005080B
!define COLORREF_SURFACE 0x000C151D
!define COLORREF_TEXT 0x00D2E2EC
!define COLORREF_ACCENT 0x005A95C8

!define MUI_ICON "noah.ico"
!define MUI_UNICON "noah.ico"
!define MUI_ABORTWARNING
!define MUI_CUSTOMFUNCTION_GUIINIT ModernGuiInit

Page custom OptionsShow OptionsLeave
!define MUI_PAGE_CUSTOMFUNCTION_SHOW InstFilesShow
!insertmacro MUI_PAGE_INSTFILES
Page custom FinishShow FinishLeave
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var Dialog
Var TitleFont
Var BodyFont
Var SmallFont
Var DesktopBox
Var PathBox
Var ExplorerBox
Var LaunchBox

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

; ---- the look ----------------------------------------------------------------
; One dark window instead of the classic wizard: MUI's white header strip,
; its lines and the branding text are hidden, and every page fills the space
; above the buttons.

Function ModernGuiInit
  ; Windows 11 draws the title bar dark, in noah's colours, with a gold
  ; border. Older Windows doesn't know these attributes and keeps its own.
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 20, *i 1, i 4)'
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 35, *i ${COLORREF_BG}, i 4)'
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 36, *i ${COLORREF_TEXT}, i 4)'
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 34, *i ${COLORREF_ACCENT}, i 4)'
  SetCtlColors $HWNDPARENT ${COLOR_TEXT} ${COLOR_BG}

  ; 1034 to 1039 are MUI's header strip, its texts, image and line; 1028 and
  ; 1256 the branding text; 1036 the line above the buttons.
  ${ForEach} $0 1034 1039 + 1
    GetDlgItem $1 $HWNDPARENT $0
    ShowWindow $1 ${SW_HIDE}
  ${Next}
  GetDlgItem $1 $HWNDPARENT 1028
  ShowWindow $1 ${SW_HIDE}
  GetDlgItem $1 $HWNDPARENT 1256
  ShowWindow $1 ${SW_HIDE}

  ; Pages are created in the place of 1018, so stretching it over the
  ; header's space makes every page use the whole window.
  GetDlgItem $0 $HWNDPARENT 1018
  GetDlgItem $1 $HWNDPARENT 1
  System::Call '*(i, i, i, i) p .r2'
  System::Call 'user32::GetClientRect(p $HWNDPARENT, p r2)'
  System::Call '*$2(i, i, i .r3, i)'
  System::Call 'user32::GetWindowRect(p r1, p r2)'
  System::Call 'user32::MapWindowPoints(p 0, p $HWNDPARENT, p r2, i 2)'
  System::Call '*$2(i, i .r4, i, i)'
  System::Free $2
  IntOp $4 $4 - 8
  System::Call 'user32::SetWindowPos(p r0, p 0, i 0, i 0, i r3, i r4, i 0x14)'

  CreateFont $TitleFont "Segoe UI Light" 26 300
  CreateFont $BodyFont "Segoe UI" 10 400
  CreateFont $SmallFont "Segoe UI" 9 400
FunctionEnd

; A checkbox with its words in a label beside it: Windows draws a themed
; checkbox's own text black whatever colour is asked for, which can't be read
; on the dark page. Clicking the words ticks the box too.
!macro OptionRow BOX TOP TEXT CLICK
  ${NSD_CreateCheckbox} 30u ${TOP} 12u 12u ""
  Pop ${BOX}
  SetCtlColors ${BOX} ${COLOR_TEXT} ${COLOR_BG}
  ${NSD_Check} ${BOX}
  ${NSD_CreateLabel} 46u ${TOP} 76% 12u "${TEXT}"
  Pop $0
  ${NSD_AddStyle} $0 ${SS_NOTIFY}
  SendMessage $0 ${WM_SETFONT} $BodyFont 1
  SetCtlColors $0 ${COLOR_TEXT} ${COLOR_BG}
  ${NSD_OnClick} $0 ${CLICK}
!macroend

!macro PageText TOP HEIGHT FONT COLOR TEXT
  ${NSD_CreateLabel} 30u ${TOP} 82% ${HEIGHT} "${TEXT}"
  Pop $0
  SendMessage $0 ${WM_SETFONT} ${FONT} 1
  SetCtlColors $0 ${COLOR} ${COLOR_BG}
!macroend

Function OptionsShow
  nsDialogs::Create 1018
  Pop $Dialog
  ${If} $Dialog == error
    Abort
  ${EndIf}
  SetCtlColors $Dialog "" ${COLOR_BG}

  !insertmacro PageText 7% 34u $TitleFont ${COLOR_TEXT} "noah"
  !insertmacro PageText 31% 22u $BodyFont ${COLOR_SOFT} "the ai code editor. it installs for you alone, so windows won't ask for an administrator."
  !insertmacro OptionRow $DesktopBox 52% "a shortcut on the desktop" ToggleDesktop
  !insertmacro OptionRow $PathBox 63% "open folders from a terminal with  noah ." TogglePath
  !insertmacro OptionRow $ExplorerBox 74% "open with noah, when you right-click in file explorer" ToggleExplorer
  !insertmacro PageText 88% 10u $SmallFont ${COLOR_MUTED} "installs to $INSTDIR"

  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:install"
  nsDialogs::Show
FunctionEnd

!macro ToggleFunction NAME BOX
  Function ${NAME}
    Pop $0
    ${NSD_GetState} ${BOX} $1
    ${If} $1 == ${BST_CHECKED}
      ${NSD_Uncheck} ${BOX}
    ${Else}
      ${NSD_Check} ${BOX}
    ${EndIf}
  FunctionEnd
!macroend
!insertmacro ToggleFunction ToggleDesktop $DesktopBox
!insertmacro ToggleFunction TogglePath $PathBox
!insertmacro ToggleFunction ToggleExplorer $ExplorerBox

!macro ChooseSection BOX SECTION
  ${NSD_GetState} ${BOX} $0
  ${If} $0 == ${BST_CHECKED}
    SectionSetFlags ${SECTION} ${SF_SELECTED}
  ${Else}
    SectionSetFlags ${SECTION} 0
  ${EndIf}
!macroend

Function OptionsLeave
  !insertmacro ChooseSection $DesktopBox ${SecDesktop}
  !insertmacro ChooseSection $PathBox ${SecPath}
  !insertmacro ChooseSection $ExplorerBox ${SecExplorer}
FunctionEnd

; The install page is NSIS's own (it runs the sections), recoloured: a title
; in place of the hidden header, the status line under it and a slim gold
; progress bar. The details list stays hidden.
Function InstFilesShow
  FindWindow $Dialog "#32770" "" $HWNDPARENT
  SetCtlColors $Dialog "" ${COLOR_BG}
  System::Call '*(i, i, i, i) p .r2'
  System::Call 'user32::GetClientRect(p $Dialog, p r2)'
  System::Call '*$2(i, i, i .r3, i .r4)'
  System::Free $2
  ; Margins and rows as fractions of the page, so they follow the DPI.
  IntOp $5 $3 * 9
  IntOp $5 $5 / 100
  IntOp $6 $3 - $5
  IntOp $6 $6 - $5

  IntOp $7 $4 * 7
  IntOp $7 $7 / 100
  IntOp $8 $4 * 20
  IntOp $8 $8 / 100
  System::Call 'user32::CreateWindowEx(i 0, w "STATIC", w "installing noah", i 0x50000000, i r5, i r7, i r6, i r8, p $Dialog, p 0, p 0, p 0) p .r9'
  SendMessage $9 ${WM_SETFONT} $TitleFont 1
  SetCtlColors $9 ${COLOR_TEXT} ${COLOR_BG}

  IntOp $7 $4 * 34
  IntOp $7 $7 / 100
  IntOp $8 $4 * 10
  IntOp $8 $8 / 100
  GetDlgItem $0 $Dialog 1006
  SendMessage $0 ${WM_SETFONT} $BodyFont 1
  SetCtlColors $0 ${COLOR_SOFT} ${COLOR_BG}
  System::Call 'user32::SetWindowPos(p r0, p 0, i r5, i r7, i r6, i r8, i 0x14)'

  IntOp $7 $4 * 52
  IntOp $7 $7 / 100
  IntOp $8 $4 * 2
  IntOp $8 $8 / 100
  ${If} $8 < 4
    StrCpy $8 4
  ${EndIf}
  GetDlgItem $0 $Dialog 1004
  ; Without the visual style the bar takes the colours asked for.
  System::Call 'uxtheme::SetWindowTheme(p r0, w " ", w " ")'
  System::Call 'user32::GetWindowLong(p r0, i -20) i .r1'
  IntOp $1 $1 & 0xFFFDFDFF
  System::Call 'user32::SetWindowLong(p r0, i -20, i r1)'
  SendMessage $0 0x409 0 ${COLORREF_ACCENT}
  SendMessage $0 0x2001 0 ${COLORREF_SURFACE}
  System::Call 'user32::SetWindowPos(p r0, p 0, i r5, i r7, i r6, i r8, i 0x34)'

  GetDlgItem $0 $Dialog 1016
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $Dialog 1027
  ShowWindow $0 ${SW_HIDE}
FunctionEnd

Function FinishShow
  nsDialogs::Create 1018
  Pop $Dialog
  ${If} $Dialog == error
    Abort
  ${EndIf}
  SetCtlColors $Dialog "" ${COLOR_BG}

  !insertmacro PageText 7% 34u $TitleFont ${COLOR_TEXT} "noah is ready"
  !insertmacro PageText 31% 22u $BodyFont ${COLOR_SOFT} "it's in your start menu. running this installer again updates noah and keeps your settings, chats and keys."
  !insertmacro OptionRow $LaunchBox 60% "open noah now" ToggleLaunch

  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:done"
  GetDlgItem $0 $HWNDPARENT 3
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $HWNDPARENT 2
  ShowWindow $0 ${SW_HIDE}
  nsDialogs::Show
FunctionEnd

!insertmacro ToggleFunction ToggleLaunch $LaunchBox

Function FinishLeave
  ${NSD_GetState} $LaunchBox $0
  ${If} $0 == ${BST_CHECKED}
    Exec '"$INSTDIR\noah.exe"'
  ${EndIf}
FunctionEnd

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
