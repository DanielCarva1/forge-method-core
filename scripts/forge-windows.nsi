Unicode true
!include "MUI2.nsh"

!ifndef PACKAGE
  !error "Pass /DPACKAGE=<prepared package directory>"
!endif
!ifndef VERSION
  !define VERSION "0.3.0"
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

; Language IDs are numeric so the strings can be declared before the pages
; (1033 = English, default and first; 1046 = Brazilian Portuguese).
; The installer picks the language from the Windows UI language automatically.
LangString WelcomeTitle 1033 "Install Forge"
LangString WelcomeTitle 1046 "Instalar o Forge"
LangString WelcomeText 1033 "Create things by chatting with an AI agent.$\r$\n$\r$\nAfter installing, connect an agent inside the app: Codex with your ChatGPT account, Claude with your Claude account, or an API key from Anthropic, OpenRouter, DeepSeek or Kimi. Your existing projects and conversations are kept."
LangString WelcomeText 1046 "Converse com um agente de IA para criar e revisar arquivos.$\r$\n$\r$\nDepois de instalar, conecte um agente dentro do aplicativo: Codex com sua conta ChatGPT, Claude com sua conta Claude ou uma chave de API da Anthropic, OpenRouter, DeepSeek ou Kimi. Projetos e conversas existentes serão preservados."
LangString FinishText 1033 "Open Forge Native from the Start menu. A short guide (README.html) is in the install folder.$\r$\n$\r$\nTo update, run the installer of the next version. Your projects and conversations are stored separately from the program."
LangString FinishText 1046 "Abra Forge Native pelo menu Iniciar. Um guia curto (LEIA-ME.html) está na pasta de instalação.$\r$\n$\r$\nPara atualizar, execute o instalador da próxima versão. Seus projetos e conversas ficam separados do programa."

!define MUI_WELCOMEPAGE_TITLE "$(WelcomeTitle)"
!define MUI_WELCOMEPAGE_TEXT "$(WelcomeText)"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${PACKAGE}\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TEXT "$(FinishText)"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "PortugueseBR"

Section "Forge"
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "${PACKAGE}\forge-desktop.exe"
  File "${PACKAGE}\LICENSE"
  File "${PACKAGE}\manifest.json"
  File "${PACKAGE}\README.html"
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
  Delete "$INSTDIR\README.html"
  Delete "$INSTDIR\LEIA-ME.html"
  !include "${PACKAGE}\uninstall-licenses.nsh"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Forge Native.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ForgeNative"
  DeleteRegKey HKCU "Software\ForgeNative"
  ; Never remove ForgeNative itself: it contains projects, drafts and history.
SectionEnd
