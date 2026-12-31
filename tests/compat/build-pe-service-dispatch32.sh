#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetACP@0 GetLastError@0 Sleep@4 \
    GetCurrentThreadId@0 GetModuleFileNameW@12 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS OpenSCManagerW@12 CreateServiceW@52 \
    StartServiceW@12 StartServiceCtrlDispatcherA@4 RegisterServiceCtrlHandlerA@8 \
    RegisterServiceCtrlHandlerExA@12 SetServiceStatus@8 ControlService@12 \
    QueryServiceStatus@8 CloseServiceHandle@4 RegDeleteKeyExW@16 >"$work/advapi32.def"
for dll in kernel32 advapi32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_service_dispatch32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
