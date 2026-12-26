#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetComputerNameW@8 GetCurrentProcessId@0 GetLastError@0 ExitProcess@4 OpenProcess@12 \
    CreateToolhelp32Snapshot@8 Process32FirstW@8 Process32NextW@8 Module32FirstW@8 Module32NextW@8 Heap32ListFirst@8 Heap32ListNext@8 \
    GetProcessId@4 GetProcessTimes@20 GetExitCodeProcess@8 DuplicateHandle@28 WaitForSingleObject@8 CloseHandle@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS OpenProcessToken@12 LookupAccountSidW@28 GetUserNameW@8 GetTokenInformation@20 >"$work/advapi32.def"
printf '%s\n' 'LIBRARY secur32.dll' EXPORTS GetComputerObjectNameW@12 >"$work/secur32.def"
printf '%s\n' 'LIBRARY gdi32.dll' EXPORTS D3DKMTOpenAdapterFromHdc@4 D3DKMTEscape@4 >"$work/gdi32.def"
for module in kernel32 advapi32 secur32 gdi32; do
    llvm-dlltool -m i386 -k -d "$work/$module.def" -l "$work/$module.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_self_process32.c" -o "$work/self.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/self.obj" "$work/kernel32.lib" "$work/advapi32.lib" "$work/secur32.lib" "$work/gdi32.lib"
