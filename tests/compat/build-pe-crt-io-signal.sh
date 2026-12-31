#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-crt-io-signal.sh DIR (io32.exe and io64.exe)
set -euo pipefail
out=${1:?expected an output directory}
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 DeleteFileA@4 GetStdHandle@4 SetStdHandle@8 >"$work/k.def"
printf '%s\n' 'LIBRARY ucrtbase.dll' EXPORTS _errno _set_invalid_parameter_handler _fdopen _fileno _open _close _read _write _lseek \
    _setmode _dup2 __acrt_iob_func fopen fputwc fputs fflush feof ungetc fgetc setbuf fclose signal raise >"$work/crt.def"
for bits in 32 64; do
    target=i686; machine=x86; cpu=i386
    if [[ $bits == 64 ]]; then
        target=x86_64; machine=x64; cpu=i386:x86-64
        sed -i 's/@[0-9]*$//' "$work/k.def"
    fi
    llvm-dlltool -m "$cpu" -k -d "$work/k.def" -l "$work/k.lib"
    llvm-dlltool -m "$cpu" -d "$work/crt.def" -l "$work/crt.lib"
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -fno-builtin \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_crt_io_signal.c" -o "$work/client.obj"
    lld-link /machine:$machine /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
        /out:"$out/io$bits.exe" "$work/client.obj" "$work/k.lib" "$work/crt.lib"
done
