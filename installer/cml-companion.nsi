; CML Companion setup. Installs for the signed-in Windows user only, in
; %LOCALAPPDATA%\Programs\CML Companion, so no admin rights are needed and the app can update itself there.
; scripts/build-windows.sh builds it. It passes VERSION, ICON, OUT, and FILES: the folder with the files to install.
Unicode true
!include "MUI2.nsh"
!define APP "CML Companion"
!define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\CMLCompanion"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"

Name "${APP} ${VERSION}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\CML Companion"
InstallDirRegKey HKCU "${UNKEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "FileDescription" "${APP} setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "CML org tool. Not made by or affiliated with Cloud Imperium Games."

!define MUI_WELCOMEPAGE_TITLE "Install ${APP} ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "This puts CML Companion on this PC for you only. It doesn't need admin rights.$\r$\n$\r$\nCML Companion reads Star Citizen's own telemetry and sends it to CML.tools for your org, only after you pair it and turn sharing on. Your aUEC balance and CrimeStat never leave your PC.$\r$\n$\r$\nIt installs its own signed updates. You can turn that off in the tray menu.$\r$\n$\r$\nIf CML Companion is running, setup closes it first."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\cml-companion.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start CML Companion now"
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Start CML Companion with Windows"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION StartWithWindows
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function StartWithWindows
  WriteRegStr HKCU "${RUNKEY}" "${APP}" '"$INSTDIR\cml-companion.exe"'
FunctionEnd

Section "Install"
  ; Close a running copy, wherever it was started from (the new app asks the old one to quit).
  InitPluginsDir
  File "/oname=$PLUGINSDIR\cml-companion.exe" "${FILES}/cml-companion.exe"
  ExecWait '"$PLUGINSDIR\cml-companion.exe" quit'
  SetOutPath "$INSTDIR"
  Delete "$INSTDIR\cml-companion.exe.old"
  Delete "$INSTDIR\cml-companion.exe.new"
  File "/oname=cml-companion.exe" "${FILES}/cml-companion.exe"
  ; Licences of the app, of CIG's SDK and of the other packages inside the app.
  File "/oname=LICENSE.txt" "${FILES}/LICENSE"
  File "${FILES}/THIRD-PARTY-NOTICES.txt"
  File "${FILES}/licenses/STAR-CITIZEN-DEVELOPER-TERMS.txt"
  File "${FILES}/licenses/STAR-CITIZEN-SDK-NOTICE.txt"
  File "${FILES}/licenses/MINGW-W64-RUNTIME.txt"
  File "${FILES}/licenses/ATKINSON-HYPERLEGIBLE-NEXT.txt"
  File "${FILES}/licenses/MPL-2.0.txt"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateDirectory "$SMPROGRAMS\CML Companion"
  CreateShortcut "$SMPROGRAMS\CML Companion\CML Companion.lnk" "$INSTDIR\cml-companion.exe"
  CreateShortcut "$SMPROGRAMS\CML Companion\Uninstall CML Companion.lnk" "$INSTDIR\Uninstall.exe"
  ; If Start with Windows was on for an older copy (for example one in Downloads), point it at this one.
  ReadRegStr $0 HKCU "${RUNKEY}" "${APP}"
  StrCmp $0 "" +2
    WriteRegStr HKCU "${RUNKEY}" "${APP}" '"$INSTDIR\cml-companion.exe"'
  WriteRegStr HKCU "${UNKEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNKEY}" "Publisher" "CML"
  WriteRegStr HKCU "${UNKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNKEY}" "DisplayIcon" "$INSTDIR\cml-companion.exe"
  WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNKEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  ExecWait '"$INSTDIR\cml-companion.exe" quit'
  Delete "$INSTDIR\cml-companion.exe"
  Delete "$INSTDIR\cml-companion.exe.old"
  Delete "$INSTDIR\cml-companion.exe.new"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  Delete "$INSTDIR\STAR-CITIZEN-DEVELOPER-TERMS.txt"
  Delete "$INSTDIR\ATKINSON-HYPERLEGIBLE-NEXT.txt"
  Delete "$INSTDIR\MPL-2.0.txt"
  Delete "$INSTDIR\STAR-CITIZEN-SDK-NOTICE.txt"
  Delete "$INSTDIR\MINGW-W64-RUNTIME.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\CML Companion\CML Companion.lnk"
  Delete "$SMPROGRAMS\CML Companion\Uninstall CML Companion.lnk"
  RMDir "$SMPROGRAMS\CML Companion"
  ReadRegStr $0 HKCU "${RUNKEY}" "${APP}"
  StrCmp $0 '"$INSTDIR\cml-companion.exe"' 0 +2
    DeleteRegValue HKCU "${RUNKEY}" "${APP}"
  DeleteRegKey HKCU "${UNKEY}"
  ; Settings, pairing and the saved passphrase are in %APPDATA%\CML Companion. A silent uninstall keeps them.
  MessageBox MB_YESNO|MB_ICONQUESTION "Also delete this PC's pairing, the saved game passphrase and your settings?$\r$\n$\r$\nChoose No if you plan to install CML Companion again." /SD IDNO IDNO keep
    Delete "$APPDATA\CML Companion\config.json"
    Delete "$APPDATA\CML Companion\config.lock"
    Delete "$APPDATA\CML Companion\config.new"
    Delete "$APPDATA\CML Companion\passphrase.bin"
    Delete "$APPDATA\CML Companion\kill-lines-unread.txt"
    RMDir "$APPDATA\CML Companion"
  keep:
SectionEnd
