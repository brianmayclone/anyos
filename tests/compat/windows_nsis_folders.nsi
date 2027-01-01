; A 32-bit installer can select either architecture for its payload.
; No installation or registry writes. Run on a fresh WXE drive.
Unicode true
Target x86-unicode
Name "Program folder check"
OutFile "folders.exe"
RequestExecutionLevel user
SilentInstall silent
SetDateSave off

!macro checkFolder actual expected error
  StrCmp "${actual}" "${expected}" +3
  SetErrorLevel ${error}
  Quit
!macroend

!define CURRENT_VERSION "Software\Microsoft\Windows\CurrentVersion"

Section
  SetRegView 32
  !insertmacro checkFolder "$PROGRAMFILES" "C:\Program Files (x86)" 11
  !insertmacro checkFolder "$PROGRAMFILES64" "C:\Program Files" 12
  !insertmacro checkFolder "$COMMONFILES64" "C:\Program Files\Common Files" 13
  SetRegView 64
  ; SetRegView affects registry reads. Use explicit folder constants
  ; for the payload independently of the current registry view.
  ReadRegStr $0 HKLM "${CURRENT_VERSION}" "ProgramFilesDir"
  !insertmacro checkFolder "$0" "C:\Program Files" 21
  !insertmacro checkFolder "$PROGRAMFILES32" "C:\Program Files (x86)" 22
  !insertmacro checkFolder "$COMMONFILES32" "C:\Program Files (x86)\Common Files" 23
  SetRegView 32
  ReadRegStr $0 HKLM "${CURRENT_VERSION}" "ProgramFilesDir"
  !insertmacro checkFolder "$0" "C:\Program Files (x86)" 31
SectionEnd
