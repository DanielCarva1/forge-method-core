Unicode true
!include "MUI2.nsh"

!ifndef PACKAGE
  !error "Pass /DPACKAGE=<prepared package directory>"
!endif
!ifndef VERSION
  !define VERSION "0.2.0"
!endif
!ifndef OUTPUT
  !define OUTPUT "${PACKAGE}\Forge-Setup.exe"
!endif

Name "Forge Native"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\ForgeNative\bin"
InstallDirRegKey HKCU "Software\ForgeNative" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUninstDetails show

!define MUI_WELCOMEPAGE_TITLE "Instalar o Forge"
!define MUI_WELCOMEPAGE_TEXT "Converse com um agente de IA para criar e revisar arquivos.$\r$\n$\r$\nVocê poderá conectar sua conta Codex dentro do aplicativo. Projetos e conversas existentes serão preservados."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${PACKAGE}\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TEXT "Abra Forge Native pelo menu Iniciar.$\r$\n$\r$\nPara atualizar, execute o instalador da próxima versão. Seus projetos e conversas ficam separados do programa."
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "PortugueseBR"

Section "Forge"
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "${PACKAGE}\forge-desktop.exe"
  File "${PACKAGE}\LICENSE"
  File "${PACKAGE}\manifest.json"
  File "${PACKAGE}\LEIA-ME.html"
  File /r "${PACKAGE}\licenses"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Forge Native.lnk" "$INSTDIR\forge-desktop.exe"
  WriteRegStr HKCU "Software\ForgeNative" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForgeNative" "DisplayName" "Forge Native"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForgeNative" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForgeNative" "Publisher" "Stable Studio"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForgeNative" "DisplayIcon" "$INSTDIR\forge-desktop.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForgeNative" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForgeNative" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForgeNative" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$INSTDIR\forge-desktop.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\manifest.json"
  Delete "$INSTDIR\LEIA-ME.html"
  !include "${PACKAGE}\uninstall-licenses.nsh"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Forge Native.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForgeNative"
  DeleteRegKey HKCU "Software\ForgeNative"
  ; Never remove ForgeNative itself: it contains projects, drafts and history.
SectionEnd
