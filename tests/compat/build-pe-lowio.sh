#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for arch in x86 x64; do
    libs=(io kernel32)
    printf '%s\n' 'LIBRARY api-ms-win-crt-stdio-l1-1-0.dll' EXPORTS _wsopen_s _wsopen_dispatch _read _write _close _lseeki64 _open _wopen _lseek _get_osfhandle _pipe _fstat64 >"$work/io.def"
    if [[ $arch == x86 ]]; then
        target=i686; machine=i386
        printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS DeleteFileW@4 ExitProcess@4 >"$work/kernel32.def"
    else
        libs+=(private)
        printf '%s\n' 'LIBRARY api-ms-win-crt-private-l1-1-0.dll' EXPORTS strrchr wcschr wcsrchr strstr >"$work/private.def"
        target=x86_64; machine=i386:x86-64
        printf '%s\n' _fstat64i32 fopen fread fclose >>"$work/io.def"
        printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS DeleteFileW ExitProcess LoadLibraryA GetProcAddress GetCurrentProcessId >"$work/kernel32.def"
    fi
    for lib in "${libs[@]}"; do
        llvm-dlltool -m "$machine" -k -d "$work/$lib.def" -l "$work/$lib.lib"
    done
    clang --target="$target"-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_lowio.c" -o "$work/io.obj"
    lld-link /machine:"$arch" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1/lowio$arch.exe" \
        "$work/io.obj" "$work"/*.lib
done
