#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-user-service.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
library() { printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$tmp/$1.def"; }
library kernel32 ExitProcess@4 GetLastError@0 CopyFileW@12 CreateDirectoryW@8 DeleteFileW@4 RemoveDirectoryW@4 GetModuleFileNameW@12 \
    GetModuleHandleW@4 GetProcAddress@8 Sleep@4 GetCommandLineW@0 WaitForSingleObject@8 GetExitCodeProcess@8
library shell32 ShellExecuteExW@4
library advapi32 OpenSCManagerW@12 CreateServiceW@52 OpenServiceW@12 DeleteService@4 QueryServiceStatus@8 ControlService@12 StartServiceW@12 \
    SetServiceObjectSecurity@12 ConvertStringSecurityDescriptorToSecurityDescriptorW@16 StartServiceCtrlDispatcherW@4 \
    RegisterServiceCtrlHandlerExW@12 SetServiceStatus@8 GetUserNameW@8
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in kernel32 shell32 advapi32; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fshort-wchar -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_user_service.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$output" "$tmp/test.obj" "$tmp"/{kernel32,shell32,advapi32}.lib
done
