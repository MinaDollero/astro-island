; Nova Island 1.8 installer (NSIS, Modern UI 2), the same install as 1.7's electron-builder one:
; for the current user only, the same "Installed apps" entry (its GUID), the same Start-menu and
; desktop shortcuts, "Run Nova Island" at the end, and the data in %APPDATA%\dynamic-nova never
; touched. Over a 1.7 install it closes the app, removes Electron's files and installs into the
; same folder. It takes electron-updater's switches too, so 1.7 updates itself into 1.8:
;   /S             silent
;   --updated      an update (keeps the user's shortcuts as they are)
;   --force-run    start Nova Island when done
; Built by build.ps1:  makensis /DVERSION=1.8.0 /DEXE=<release exe> /DOUT=<setup exe> nova-island.nsi

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "WordFunc.nsh"
!include "LogicLib.nsh"

!define APP "Astro Island" ; installer title, install folder, shortcut name
!define APPEXE "Astro-Island.exe" ; installed exe name (explicit, no space)
!define OLDAPP "Nova Island" ; pre-rename identity: old shortcuts + %LOCALAPPDATA%\Nova Island\EBWebView data path (must not move)
!define DISPLAY "Astro Island" ; user-visible name
!define PUBLISHER "Mina Botros"
; Astro Island is a separate install with its own Installed-apps entry. The old Nova Island
; entry (HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\a9c08701-fc32-5535-8c18-9dda7436a24c,
; electron-builder's UUID v5 of com.dynamicnova.app) is left untouched for manual removal.
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Astro Island"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define RUN_VALUE "electron.app.Nova Island"
!define WEBVIEW2 "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!define ROOT "..\..\.."

Name "${DISPLAY}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
BrandingText "${DISPLAY} ${VERSION} by ${PUBLISHER}"
ShowInstDetails nevershow
ShowUninstDetails nevershow

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${DISPLAY}"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "FileDescription" "${DISPLAY} Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (C) 2026 ${PUBLISHER}. All rights reserved."

!define MUI_ICON "${ROOT}\build\icon.ico"
!define MUI_UNICON "${ROOT}\build\icon.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "art\sidebar.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "art\sidebar.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "art\header.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "art\header.bmp"
!define MUI_ABORTWARNING

!define MUI_WELCOMEPAGE_TITLE "Welcome to ${DISPLAY} ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "A living island for your Windows desktop: music, prayer times, downloads, apps and more, right at the top of the screen.$\r$\n$\r$\nYour settings are kept if ${DISPLAY} is already installed.$\r$\n$\r$\nClick Next to continue."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${ROOT}\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Run ${DISPLAY}"
!define MUI_FINISHPAGE_RUN_FUNCTION RunApp
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Var IsUpdate

; Starts Nova Island as the signed-in user, also from an installer that has admin rights (a 1.7
; install in Program Files): Explorer starts it, so it never runs as admin.
!macro StartApp
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\${APPEXE}"'
!macroend

Function RunApp
  !insertmacro StartApp
FunctionEnd

; $0 = 1 when this installer may write in $INSTDIR (made if it's missing)
Function CanWrite
  StrCpy $0 0
  ClearErrors
  CreateDirectory "$INSTDIR"
  FileOpen $9 "$INSTDIR\.nova-write-test" w
  ${IfNot} ${Errors}
    FileClose $9
    Delete "$INSTDIR\.nova-write-test"
    StrCpy $0 1
  ${EndIf}
FunctionEnd

; Nova Island is running (1.7 or 1.8): close it, with the WebView2 / Electron processes it started
!macro CloseApp
  nsExec::Exec 'taskkill /F /T /IM "${APPEXE}"'
  Pop $0
  Sleep 800
  ; (1.8.7) until the old exe can be written (up to 10 s): a copy still closing kept it locked,
  ; the File below then failed without a word in a silent update, and the old version stayed
  StrCpy $R8 0
  ${DoWhile} ${FileExists} "$INSTDIR\${APPEXE}"
    ClearErrors
    FileOpen $R9 "$INSTDIR\${APPEXE}" a
    ${IfNot} ${Errors}
      FileClose $R9
      ${Break}
    ${EndIf}
    IntOp $R8 $R8 + 1
    ${If} $R8 >= 40
      ${Break}
    ${EndIf}
    Sleep 250
  ${Loop}
!macroend

Function .onInit
  ${GetParameters} $R0
  StrCpy $IsUpdate 0
  ClearErrors
  ${GetOptions} $R0 "--updated" $R1
  ${IfNot} ${Errors}
    StrCpy $IsUpdate 1
  ${EndIf}

  ; where it is installed already: 1.8 writes InstallLocation; 1.7 only an UninstallString whose
  ; folder holds the uninstaller, with the app in it or in its "Nova Island" subfolder
  ReadRegStr $0 HKCU "${UNINST_KEY}" "InstallLocation"
  ${If} $0 != ""
  ${AndIf} ${FileExists} "$0\${APPEXE}"
    StrCpy $INSTDIR $0
  ${Else}
    ReadRegStr $0 HKCU "${UNINST_KEY}" "UninstallString"
    ${If} $0 != ""
      ${WordFind} $0 '"' "+1" $1
      ${GetParent} $1 $2
      ${If} ${FileExists} "$2\${APP}\${APPEXE}"
        StrCpy $INSTDIR "$2\${APP}"
      ${ElseIf} ${FileExists} "$2\${APPEXE}"
        StrCpy $INSTDIR $2
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ; 1.7 let people install into a folder of their choice, often C:\Program Files\Nova Island,
  ; which this installer (no admin rights) can't write to: 1.8.0's update closed 1.7 there and
  ; then couldn't put itself in. Now it asks Windows for admin rights once, for that folder.
  Call CanWrite
  ${If} $0 == 0
    ClearErrors
    ${GetOptions} $R0 "--elevated" $R1
    ${If} ${Errors}
      ClearErrors
      ExecShell "runas" "$EXEPATH" "$R0 --elevated"
      ${If} ${Errors}
        ; no admin rights: the version that's there runs again, as before
        ClearErrors
        ${GetOptions} $R0 "--force-run" $R1
        ${IfNot} ${Errors}
          !insertmacro StartApp
        ${ElseIfNot} ${Silent}
          MessageBox MB_OK|MB_ICONEXCLAMATION "${DISPLAY} is installed in $INSTDIR, and updating it there needs administrator rights.$\r$\n$\r$\nRun the installer again and choose Yes when Windows asks."
        ${EndIf}
      ${EndIf}
      Quit
    ${EndIf}
  ${EndIf}

  ; WebView2 draws Nova's pages; Windows 11 has it, an old Windows 10 may not
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WEBVIEW2}" "pv"
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WEBVIEW2}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ${IfNot} ${Silent}
      MessageBox MB_YESNO|MB_ICONINFORMATION "${DISPLAY} needs Microsoft Edge WebView2, a free part of Windows that is missing on this PC.$\r$\n$\r$\nOpen Microsoft's download page now? (${DISPLAY} installs either way.)" IDNO +2
      ExecShell "open" "https://go.microsoft.com/fwlink/p/?LinkId=2124703"
    ${EndIf}
  ${EndIf}
FunctionEnd

Section "Install"
  nsExec::Exec 'taskkill /F /T /IM "${OLDAPP}.exe"' ; pre-rename copy (same window class)
  Pop $0
  !insertmacro CloseApp
  SetOutPath "$INSTDIR"

  ; over 1.7: Electron's files go (the app's data lives in %APPDATA% and stays)
  ${If} ${FileExists} "$INSTDIR\resources\app.asar"
    RMDir /r "$INSTDIR\resources"
    RMDir /r "$INSTDIR\locales"
    Delete "$INSTDIR\*.pak"
    Delete "$INSTDIR\*.dll"
    Delete "$INSTDIR\*.bin"
    Delete "$INSTDIR\*.dat"
    Delete "$INSTDIR\vk_swiftshader_icd.json"
    Delete "$INSTDIR\LICENSE.electron.txt"
    Delete "$INSTDIR\LICENSES.chromium.html"
  ${EndIf}
  Delete "$INSTDIR\uninstallerIcon.ico" ; 1.7 leftover if reusing a folder
  ; the old Nova Island install/entry is left untouched (separate app, manual removal)
  ; 1.7's update downloads (the last one is often ~110 MB)
  RMDir /r "$LOCALAPPDATA\nova-island-updater\pending"

  ; (1.8.7) a write that fails is tried again, then said: never the old version left in place
  ; quietly as if updated
  ClearErrors
  File "/oname=${APPEXE}" "${EXE}"
  ${If} ${Errors}
    Sleep 2000
    ClearErrors
    File "/oname=${APPEXE}" "${EXE}"
  ${EndIf}
  ${If} ${Errors}
    SetErrorLevel 2
    MessageBox MB_ICONSTOP "Astro Island is still running and couldn't be replaced. Close it and run the installer again." /SD IDOK
    Abort
  ${EndIf}
  WriteUninstaller "$INSTDIR\Uninstall ${APP}.exe"

  ; Installed apps
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${DISPLAY}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "Comments" "A living island for your Windows desktop"
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "https://github.com/MinaDollero/astro-island"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${APPEXE},0"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall ${APP}.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall ${APP}.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" $0

  ; shortcuts: the Start menu always; the desktop on a new install, and kept as it is on an update
  Delete "$SMPROGRAMS\${OLDAPP}.lnk" ; pre-rename shortcut
  CreateShortcut "$SMPROGRAMS\${DISPLAY}.lnk" "$INSTDIR\${APPEXE}" "" "$INSTDIR\${APPEXE}" 0
  ${If} $IsUpdate == 0
  ${OrIf} ${FileExists} "$DESKTOP\${OLDAPP}.lnk"
  ${OrIf} ${FileExists} "$DESKTOP\${DISPLAY}.lnk"
    Delete "$DESKTOP\${OLDAPP}.lnk"
    CreateShortcut "$DESKTOP\${DISPLAY}.lnk" "$INSTDIR\${APPEXE}" "" "$INSTDIR\${APPEXE}" 0
  ${EndIf}

  ; Start with Windows, if it was on: the new path (1.7's could point at a folder that moved)
  ReadRegStr $0 HKCU "${RUN_KEY}" "${RUN_VALUE}"
  ${If} $0 != ""
    WriteRegStr HKCU "${RUN_KEY}" "${RUN_VALUE}" '"$INSTDIR\${APPEXE}"'
  ${EndIf}

  ; electron-updater's "--force-run": start it again after a silent update
  ${If} ${Silent}
    ${GetParameters} $R0
    ClearErrors
    ${GetOptions} $R0 "--force-run" $R1
    ${IfNot} ${Errors}
      !insertmacro StartApp
    ${EndIf}
  ${EndIf}
SectionEnd

Function un.onInit
  ; nothing to ask in a silent uninstall
FunctionEnd

Section "Uninstall"
  !insertmacro CloseApp
  Delete "$INSTDIR\${APPEXE}"
  Delete "$INSTDIR\Uninstall ${APP}.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${DISPLAY}.lnk"
  Delete "$SMPROGRAMS\${OLDAPP}.lnk"
  Delete "$DESKTOP\${DISPLAY}.lnk"
  Delete "$DESKTOP\${OLDAPP}.lnk"
  DeleteRegValue HKCU "${RUN_KEY}" "${RUN_VALUE}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${RUN_VALUE}"
  DeleteRegKey HKCU "${UNINST_KEY}"
  ; WebView2's cache; the settings in %APPDATA%\dynamic-nova stay, like 1.7
  RMDir /r "$LOCALAPPDATA\${OLDAPP}\EBWebView"
  RMDir "$LOCALAPPDATA\${OLDAPP}"
SectionEnd
