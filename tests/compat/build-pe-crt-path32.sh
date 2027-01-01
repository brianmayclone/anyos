#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-crt-path32.sh OUTPUT.exe
set -euo pipefail
out=${1:?expected a PE32 output path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetCurrentDirectoryW@8 >"$work/k.def"
printf '%s\n' 'LIBRARY api-ms-win-crt-filesystem-l1-1-0.dll' EXPORTS _splitpath_s _access_s \
    _waccess_s _wmkdir _wchdir _wrmdir >"$work/path.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
llvm-dlltool -m i386 -d "$work/path.def" -l "$work/path.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_crt_path32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$out" "$work/client.obj" "$work"/*.lib
