Unicode true
Name "anyOS NSIS probe"
OutFile "nsprobe.exe"
RequestExecutionLevel user
SilentInstall silent
SilentUnInstall silent
InstallDir "C:\NsProbe"

!macro mark phase
  System::Call 'kernel32::GetTickCount() i .r0'
  FileOpen $1 "C:\ns-times.txt" a
  FileSeek $1 0 END
  FileWrite $1 "${phase} $0$\r$\n"
  FileClose $1
!macroend

Function .onInit
  !insertmacro mark init
FunctionEnd

Section
  !insertmacro mark install
  SetOutPath "$INSTDIR"
  File /oname=sample.txt "windows_nsis_probe.nsi"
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
  RMDir "$INSTDIR"
  IfErrors failed
  !insertmacro mark removed
  Goto done
failed:
  SetErrorLevel 13
done:
SectionEnd
