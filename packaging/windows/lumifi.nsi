; LumiFi installer for Windows, as LumiPDF's: for the current user only (no administrator
; prompt), in %LOCALAPPDATA%\Programs\LumiFi, with Start menu and desktop shortcuts and an entry
; in "App installate". LumiFi updates itself by running a newer copy of this installer silently.
;
; Build: makensis /DVERSION=0.8.1-beta /DLABEL="Beta 0.8.1" /DEXE=path\LumiFi.exe /DOUT=out\setup.exe lumifi.nsi
;
; Options:
;   /S     silent (the updates)
;   /RUN   start LumiFi when done (the silent update after "Riavvia per aggiornare")

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef LABEL
  !define LABEL "${VERSION}"
!endif
!ifndef EXE
  !define EXE "..\..\target\release\lumifi.exe"
!endif
!ifndef OUT
  !define OUT "LumiFi-Setup.exe"
!endif

!define NAME "LumiFi"
!define PUBLISHER "hydese"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\LumiFi"

Name "${NAME}"
Caption "Installazione di ${NAME} ${LABEL}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\LumiFi"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
BrandingText "${NAME} ${LABEL}"

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"

!define MUI_ICON "lumifi.ico"
!define MUI_UNICON "lumifi.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\LumiFi.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Apri LumiFi"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Italian"

VIProductVersion "0.0.0.0"
VIAddVersionKey /LANG=${LANG_ITALIAN} "ProductName" "${NAME}"
VIAddVersionKey /LANG=${LANG_ITALIAN} "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_ITALIAN} "FileDescription" "Installazione di ${NAME}"
VIAddVersionKey /LANG=${LANG_ITALIAN} "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_ITALIAN} "CompanyName" "${PUBLISHER}"
VIAddVersionKey /LANG=${LANG_ITALIAN} "LegalCopyright" "GPL v3"

; LumiFi must be closed before its files are replaced. An update starts this installer as LumiFi
; quits: give it a moment, then close what is left.
!macro CloseLumiFi
  Sleep 800
  nsExec::Exec 'taskkill /IM LumiFi.exe'
  Sleep 1200
  nsExec::Exec 'taskkill /F /IM LumiFi.exe'
  Sleep 300
!macroend

Section "LumiFi" Main
  SectionIn RO
  !insertmacro CloseLumiFi
  SetOutPath "$INSTDIR"
  ; A file still in use is retried for a few seconds before giving up.
  StrCpy $0 0
  retry:
    ClearErrors
    File "/oname=LumiFi.exe" "${EXE}"
    ${If} ${Errors}
      IntOp $0 $0 + 1
      ${If} $0 < 10
        Sleep 500
        Goto retry
      ${EndIf}
      MessageBox MB_ICONSTOP "Non riesco a sostituire LumiFi.exe: chiudi LumiFi e riprova." /SD IDOK
      Abort
    ${EndIf}
  File "lumifi.ico"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateShortcut "$SMPROGRAMS\LumiFi.lnk" "$INSTDIR\LumiFi.exe" "" "$INSTDIR\LumiFi.exe" 0
  ; The desktop shortcut only the first time (an update doesn't bring back one you deleted).
  ${IfNot} ${Silent}
    CreateShortcut "$DESKTOP\LumiFi.lnk" "$INSTDIR\LumiFi.exe" "" "$INSTDIR\LumiFi.exe" 0
  ${EndIf}

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\LumiFi.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/hydese/LumiFI"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ; lumifi://jam/CODE links open LumiFi.
  WriteRegStr HKCU "Software\Classes\lumifi" "" "URL:LumiFi"
  WriteRegStr HKCU "Software\Classes\lumifi" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\lumifi\DefaultIcon" "" "$INSTDIR\LumiFi.exe,0"
  WriteRegStr HKCU "Software\Classes\lumifi\shell\open\command" "" '"$INSTDIR\LumiFi.exe" "%1"'
  ; Skins have LumiFi's icon and open with it.
  WriteRegStr HKCU "Software\Classes\.lumiskin" "" "LumiFi.Skin"
  WriteRegStr HKCU "Software\Classes\LumiFi.Skin" "" "Skin di LumiFi"
  WriteRegStr HKCU "Software\Classes\LumiFi.Skin\DefaultIcon" "" "$INSTDIR\LumiFi.exe,0"
  WriteRegStr HKCU "Software\Classes\LumiFi.Skin\shell\open\command" "" '"$INSTDIR\LumiFi.exe" "%1"'
  ${GetSize} "$INSTDIR" "/S=0K" $1 $2 $3
  IntFmt $1 "0x%08X" $1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" "$1"

  ; Windows caches icons: refresh the shortcuts (as LumiPDF does).
  System::Call 'shell32::SHChangeNotify(i 0x00002000, i 0x0005, w "$DESKTOP\LumiFi.lnk", p 0)'
  System::Call 'shell32::SHChangeNotify(i 0x00002000, i 0x0005, w "$SMPROGRAMS\LumiFi.lnk", p 0)'
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'

  ; The silent update after "Riavvia per aggiornare" starts the new LumiFi.
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/RUN" $R1
  ${IfNot} ${Errors}
    Exec '"$INSTDIR\LumiFi.exe"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  !insertmacro CloseLumiFi
  Delete "$INSTDIR\LumiFi.exe"
  Delete "$INSTDIR\LumiFi.exe.old"
  Delete "$INSTDIR\lumifi.ico"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\LumiFi.lnk"
  Delete "$DESKTOP\LumiFi.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "Software\Classes\lumifi"
  DeleteRegKey HKCU "Software\Classes\LumiFi.Skin"
  DeleteRegKey HKCU "Software\Classes\.lumiskin"
  ; Settings, playlists, the Spotify sign-in and the skins stay (in AppData), as in LumiPDF.
SectionEnd
