#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 Sleep@4 QueryPerformanceCounter@4 \
    QueryPerformanceFrequency@4 GetTickCount@0 GetTickCount64@0 >"$tmp/kernel32.def"
llvm-dlltool -m i386 -k -d "$tmp/kernel32.def" -l "$tmp/pe32.lib"
sed -E 's/@[0-9]+$//' "$tmp/kernel32.def" >"$tmp/win64.def"
llvm-dlltool -m i386:x86-64 -d "$tmp/win64.def" -l "$tmp/pe64.lib"
printf '%s\n' 'LIBRARY ntdll.dll' EXPORTS NtQueryPerformanceCounter >"$tmp/ntdll.def"
llvm-dlltool -m i386:x86-64 -d "$tmp/ntdll.def" -l "$tmp/ntdll.lib"
flags=(-Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror -c "$(dirname "$0")/windows_counter.c")
clang --target=i686-pc-windows-msvc "${flags[@]}" -o "$tmp/pe32.obj"
clang --target=x86_64-pc-windows-msvc "${flags[@]}" -o "$tmp/pe64.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1/counter32.exe" \
    "$tmp/pe32.obj" "$tmp/pe32.lib"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1/counter64.exe" \
    "$tmp/pe64.obj" "$tmp/pe64.lib" "$tmp/ntdll.lib"
