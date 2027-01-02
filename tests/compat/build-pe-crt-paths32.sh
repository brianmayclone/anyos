#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-crt-paths32.sh FILE
set -euo pipefail
out=${1:?expected an output file}
mkdir -p "$(dirname "$out")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetTempPathA@8 GetTempPathW@8 MultiByteToWideChar@24 \
    GetTempFileNameA@16 RemoveDirectoryW@4 DeleteFileA@4 GetFileAttributesA@4 SetFileAttributesA@8 >"$work/k.def"
printf '%s\n' 'LIBRARY ucrtbase.dll' EXPORTS _wmkdir _chmod _wchmod rename _fstat64i32 _errno \
    _open _close _write _read _fstat64 >"$work/crt.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
llvm-dlltool -m i386 -d "$work/crt.def" -l "$work/crt.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_crt_paths32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$out" "$work/client.obj" "$work/k.lib" "$work/crt.lib"
