Unicode true
SetDateSave off
Name "anyOS NSIS probe"
OutFile "nsprobe.exe"
RequestExecutionLevel user
!ifdef WIZARD
Page directory
Page instfiles
AutoCloseWindow true
!else
SilentInstall silent
!endif
SilentUnInstall silent
!ifdef PROGRAM_FOLDER
InstallDir "$PROGRAMFILES${PROGRAM_FOLDER}\NsProbe"
!else
InstallDir "C:\NsProbe"
!endif

!ifdef BUFFER_MARKERS
Var markers
!endif

!macro mark phase
  System::Call 'kernel32::GetTickCount() i .r0'
!ifdef BUFFER_MARKERS
  StrCpy $markers "$markers${phase} $0$\r$\n"
!if "${phase}" == "installed"
  !insertmacro flushMarkers
!else if "${phase}" == "removed"
  !insertmacro flushMarkers
!endif
!else
  FileOpen $1 "C:\ns-times.txt" a
  FileSeek $1 0 END
  FileWrite $1 "${phase} $0$\r$\n"
  FileClose $1
!endif
!macroend

!macro flushMarkers
  FileOpen $1 "C:\ns-times.txt" a
  FileSeek $1 0 END
  FileWrite $1 "$markers"
  FileClose $1
!macroend

Function .onInit
  !insertmacro mark init
FunctionEnd

Section
  !insertmacro mark install
  SetOutPath "$INSTDIR"
  File /oname=sample.txt "payload.bin"
!ifdef LAUNCH
  File "launch.exe"
!endif
  WriteUninstaller "$INSTDIR\remove.exe"
  IfErrors failed
  !insertmacro mark installed
  Goto done
failed:
  SetErrorLevel 12
done:
SectionEnd

Function un.onInit
  !insertmacro mark uninit
FunctionEnd

Section "Uninstall"
  !insertmacro mark remove
  IfFileExists "$INSTDIR\sample.txt" 0 failed
  Delete "$INSTDIR\sample.txt"
  Delete "$INSTDIR\remove.exe"
!ifdef LAUNCH
  Delete "$INSTDIR\launch.exe"
!endif
  RMDir "$INSTDIR"
  IfErrors failed
  !insertmacro mark removed
  Goto done
failed:
  SetErrorLevel 13
done:
SectionEnd
