#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:?expected an output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess DeleteFileA GetStdHandle SetStdHandle GetFileType GetLastError >"$work/k.def"
printf '%s\n' 'LIBRARY ucrtbase.dll' EXPORTS _get_osfhandle _open _close _read _write _lseek _setmode _dup2 >"$work/crt.def"
for lib in k crt; do
    llvm-dlltool -m i386:x86-64 -d "$work/$lib.def" -l "$work/$lib.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_std_handles64.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$out" "$work/client.obj" "$work/k.lib" "$work/crt.lib"
