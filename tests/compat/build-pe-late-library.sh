#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-late-library.sh late.exe  (late.dll goes beside it)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS ExitProcess LoadLibraryA GetProcAddress VirtualQuery VirtualProtect \
    ReadProcessMemory WriteProcessMemory GetCurrentProcess K32GetProcessMemoryInfo CopyFileA DeleteFileA CreateFileA \
    WriteFile GetFileSize CloseHandle GetStdHandle GetTickCount64 >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
flags=(--target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -Wall -Wextra -Werror)
for name in late_dll late_library; do
    clang "${flags[@]}" -c "$here/windows_$name.c" -o "$work/$name.obj"
done
lld-link /dll /machine:x64 /nodefaultlib /entry:DllMain /dynamicbase /base:0x180000000 \
    /export:answer /export:blocks,DATA /export:marker,DATA /export:numbers,DATA \
    /out:"${1%/*}/late.dll" /implib:"$work/late.lib" "$work/late_dll.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/late_library.obj" "$work/kernel32.lib"
