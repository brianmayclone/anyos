#!/bin/sh
# Build the two PE32 fixtures for the WXE local-server regression test.
set -eu
d=${1:?provide an output directory}
mkdir -p "$d"
src=$(dirname "$0")/windows_local_server.c
def() {
 dll=$1;shift
 printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$d/$dll.def"
 llvm-dlltool -m i386 -k -d "$d/$dll.def" -l "$d/$dll.lib"
}
def kernel32 ExitProcess@4 GetCurrentThreadId@0 GetTickCount@0 CreateProcessA@40 WaitForSingleObject@8 GetExitCodeProcess@8 CloseHandle@4
def user32 PeekMessageW@20 TranslateMessage@4 DispatchMessageW@4
def ole32 CoInitializeEx@8 CoUninitialize@0 CoGetClassObject@20 CoRegisterClassObject@20 CoRevokeClassObject@4 GetRunningObjectTable@8 CreateItemMoniker@12 CreateFileMoniker@8 CoDisconnectObject@8
for file in localtest localclient;do
 opts=
 if [ "$file" = localclient ]; then opts=-DCLIENT;fi
 clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror $opts -c "$src" -o "$d/$file.obj"
 lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$d/$file.exe" "$d/$file.obj" "$d/kernel32.lib" "$d/user32.lib" "$d/ole32.lib"
 file "$d/$file.exe";objdump -p "$d/$file.exe"|grep 'DLL Name'
done
