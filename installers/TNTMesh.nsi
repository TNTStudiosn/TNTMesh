Unicode true
Name "TNTMesh"
OutFile "${OutputExe}"
InstallDir "$LOCALAPPDATA\Programs\TNTMesh"
InstallDirRegKey HKCU "Software\TNTStudios\TNTMesh" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
CRCCheck force
ShowInstDetails show

VIProductVersion "${WindowsVersion}"
VIAddVersionKey /LANG=1033 "ProductName" "TNTMesh"
VIAddVersionKey /LANG=1033 "CompanyName" "TNTStudios"
VIAddVersionKey /LANG=1033 "FileDescription" "TNTMesh x64 Setup"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Copyright TNTStudios"
VIAddVersionKey /LANG=1033 "FileVersion" "${Version}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${Version}"

!include "MUI2.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"

!define UninstallKey "Software\Microsoft\Windows\CurrentVersion\Uninstall\TNTStudios.TNTMesh"
!define ProgId "TNTStudios.TNTMesh.Project"

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Spanish"

LangString UnsupportedPlatform ${LANG_ENGLISH} "TNTMesh requires 64-bit Windows."
LangString UnsupportedPlatform ${LANG_SPANISH} "TNTMesh requiere Windows de 64 bits."
LangString ShortcutLabel ${LANG_ENGLISH} "Desktop shortcut"
LangString ShortcutLabel ${LANG_SPANISH} "Acceso directo en el escritorio"
LangString AssociationLabel ${LANG_ENGLISH} "Register .tntmesh projects"
LangString AssociationLabel ${LANG_SPANISH} "Registrar proyectos .tntmesh"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "$(UnsupportedPlatform)"
    Abort
  ${EndIf}
FunctionEnd

Section "TNTMesh" Main
  SectionIn RO
  SetOutPath "$INSTDIR"
  File "${Payload}\TNTMesh.exe"
  File "${Payload}\msvcp140.dll"
  File "${Payload}\vcruntime140.dll"
  File "${Payload}\vcruntime140_1.dll"
  File "${Payload}\LICENSE.txt"
  File "${Payload}\THIRD-PARTY.html"
  File "${Payload}\MANIFOLD-LICENSE.txt"
  File "${Payload}\CLIPPER2-LICENSE.txt"
  File "${Payload}\SOURCE.txt"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\TNTMesh.lnk" "$INSTDIR\TNTMesh.exe"
  WriteRegStr HKCU "Software\TNTStudios\TNTMesh" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UninstallKey}" "DisplayName" "TNTMesh"
  WriteRegStr HKCU "${UninstallKey}" "DisplayVersion" "${Version}"
  WriteRegStr HKCU "${UninstallKey}" "DisplayIcon" "$INSTDIR\TNTMesh.exe"
  WriteRegStr HKCU "${UninstallKey}" "Publisher" "TNTStudios"
  WriteRegStr HKCU "${UninstallKey}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UninstallKey}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UninstallKey}" "NoModify" 1
  WriteRegDWORD HKCU "${UninstallKey}" "NoRepair" 1
SectionEnd

Section /o "$(ShortcutLabel)" Shortcut
  CreateShortcut "$DESKTOP\TNTMesh.lnk" "$INSTDIR\TNTMesh.exe"
SectionEnd

Section "$(AssociationLabel)" Association
  WriteRegStr HKCU "Software\Classes\${ProgId}" "" "TNTMesh Project"
  WriteRegStr HKCU "Software\Classes\${ProgId}\DefaultIcon" "" "$INSTDIR\TNTMesh.exe,0"
  WriteRegStr HKCU "Software\Classes\${ProgId}\shell\open\command" "" '"$INSTDIR\TNTMesh.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\.tntmesh\OpenWithProgids" "${ProgId}" ""
  ReadRegStr $0 HKCU "Software\Classes\.tntmesh" ""
  ${If} $0 == ""
    ReadRegStr $0 HKLM "Software\Classes\.tntmesh" ""
    ${If} $0 == ""
      WriteRegStr HKCU "Software\Classes\.tntmesh" "" "${ProgId}"
    ${EndIf}
  ${EndIf}
  System::Call "shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)"
SectionEnd

Section "Uninstall"
  DeleteRegKey HKCU "${UninstallKey}"
  DeleteRegValue HKCU "Software\TNTStudios\TNTMesh" "InstallLocation"
  DeleteRegKey /ifempty HKCU "Software\TNTStudios\TNTMesh"
  ReadRegStr $0 HKCU "Software\Classes\.tntmesh" ""
  ${If} $0 == "${ProgId}"
    DeleteRegValue HKCU "Software\Classes\.tntmesh" ""
  ${EndIf}
  DeleteRegValue HKCU "Software\Classes\.tntmesh\OpenWithProgids" "${ProgId}"
  DeleteRegKey /ifempty HKCU "Software\Classes\.tntmesh\OpenWithProgids"
  DeleteRegKey /ifempty HKCU "Software\Classes\.tntmesh"
  DeleteRegKey HKCU "Software\Classes\${ProgId}"
  System::Call "shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)"
  Delete "$DESKTOP\TNTMesh.lnk"
  Delete "$SMPROGRAMS\TNTMesh.lnk"
  Delete "$INSTDIR\TNTMesh.exe"
  Delete "$INSTDIR\msvcp140.dll"
  Delete "$INSTDIR\vcruntime140.dll"
  Delete "$INSTDIR\vcruntime140_1.dll"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY.html"
  Delete "$INSTDIR\MANIFOLD-LICENSE.txt"
  Delete "$INSTDIR\CLIPPER2-LICENSE.txt"
  Delete "$INSTDIR\SOURCE.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
