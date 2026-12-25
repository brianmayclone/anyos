#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-service-calls32.sh PE32.exe
# The guest needs any PE32 library without dependencies as C:\plugin32.dll.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
declare -A names=(
    [kernel32]="ExitProcess@4 GetLastError@0 SetDllDirectoryW@4 SetDllDirectoryA@4 GetDllDirectoryW@8 CreateDirectoryW@8
        CopyFileW@12 DeleteFileW@4 GetModuleFileNameW@12 LoadLibraryW@4 FreeLibrary@4 GetCurrentProcess@0
        GetLogicalProcessorInformationEx@12"
    [advapi32]="OpenProcessToken@12 GetTokenInformation@20 SetTokenInformation@16 OpenTraceA@4 CloseTrace@8"
    [crypt32]="CertOpenSystemStoreW@8 CertCloseStore@8"
    [psapi]="GetModuleFileNameExW@16"
    [cfgmgr32]="CM_Locate_DevNodeA@12"
)
libs=()
for dll in "${!names[@]}"; do
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS ${names[$dll]} >"$work/$dll.def"
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
    libs+=("$work/$dll.lib")
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_service_calls32.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:entry /subsystem:console /timestamp:0 /out:"$1" "$work/test.obj" "${libs[@]}"
