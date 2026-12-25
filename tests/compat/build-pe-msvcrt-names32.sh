#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-msvcrt-names32.sh PE32.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' "LIBRARY msvcrt.dll" EXPORTS abs _snwprintf _itoa _i64toa _strrev _strupr _memicmp _fullpath _getcwd \
    _chdir _mkdir _rmdir _splitpath _makepath _stat free _errno "_iob DATA" __iob_func fprintf _ftol >"$work/msvcrt.def"
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS LoadLibraryA@4 GetProcAddress@8 GetFileAttributesExA@12 ExitProcess@4 \
    >"$work/kernel32.def"
for dll in msvcrt kernel32; do llvm-dlltool -k -m i386 -d "$work/$dll.def" -l "$work/$dll.lib"; done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_msvcrt_names32.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /safeseh:no \
    /out:"$1" "$work/test.obj" "$work/msvcrt.lib" "$work/kernel32.lib"
