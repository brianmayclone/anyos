#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the PE32 API-set probe without a Windows SDK.
set -euo pipefail
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryExA@12 GetProcAddress@8 \
    GetLastError@0 GetModuleHandleA@4 GetModuleFileNameA@12 FreeLibrary@4 >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_core_sets32.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no \
    /out:"$out" "$work/test.obj" "$work/kernel32.lib"
