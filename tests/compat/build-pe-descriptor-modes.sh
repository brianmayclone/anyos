#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-descriptor-modes.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
crt='_open _wopen _sopen _read _write _close _dup _lseek _open_osfhandle _set_fmode __p__fmode _errno fopen fwrite fclose'
system='ExitProcess@4 DeleteFileW@4 GetFileAttributesW@4 SetFileAttributesW@8 CreatePipe@16'
for arch in x86 x64; do
    if [[ $arch == x86 ]]; then target=i686 machine=i386 out=$1 names=$system
    else target=x86_64 machine=i386:x86-64 out=$2 names=$(sed 's/@[0-9]*//g' <<<"$system"); fi
    printf '%s\n' 'LIBRARY ucrtbase.dll' EXPORTS $crt >"$work/crt.def"
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS $names >"$work/kernel32.def"
    for lib in crt kernel32; do llvm-dlltool -m "$machine" -k -d "$work/$lib.def" -l "$work/$lib.lib"; done
    clang --target="$target"-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_descriptor_modes.c" -o "$work/test.obj"
    lld-link /machine:"$arch" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" "$work"/*.lib
done
