#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-isatty32.sh FILE
set -euo pipefail
out=${1:?expected a PE32 output filename}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetModuleFileNameW@12 GetFileType@4 CreatePipe@16 >"$work/k.def"
printf '%s\n' 'LIBRARY MSVCRT.dll' EXPORTS _errno _isatty _wopen _get_osfhandle _open_osfhandle _read _write _close >"$work/crt.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
llvm-dlltool -m i386 -d "$work/crt.def" -l "$work/crt.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_isatty32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$out" "$work/client.obj" "$work/k.lib" "$work/crt.lib"
