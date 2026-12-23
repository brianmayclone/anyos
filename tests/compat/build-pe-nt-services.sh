#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-ntsvc64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS ExitProcess GetModuleHandleA GetProcAddress VirtualAlloc CreateFileW SetFilePointerEx CloseHandle \
    VirtualProtect >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_nt_services.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" "$work/kernel32.lib"
