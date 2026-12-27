#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-d3dcompiler.sh PE32.exe PE64.exe : the probe for d3dcompiler_47.dll
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf 'LIBRARY kernel32.dll\nEXPORTS\n LoadLibraryW@4\n GetProcAddress@8\n ExitProcess@4\n CreateFileW@28\n WriteFile@20\n CloseHandle@4\n DeleteFileW@4\n' >"$tmp/kernel32.def"
printf 'LIBRARY version.dll\nEXPORTS\n GetFileVersionInfoSizeW@8\n' >"$tmp/version.def"
build() { # MACHINE TARGET LINKER OUT
    for dll in kernel32 version; do
        if [[ $1 == i386 ]]; then cp "$tmp/$dll.def" "$tmp/now.def"; else sed 's/@[0-9]*$//' "$tmp/$dll.def" >"$tmp/now.def"; fi
        llvm-dlltool -m "$1" -k -d "$tmp/now.def" -l "$tmp/$dll.lib"
    done
    clang --target="$2" -O2 -ffreestanding -fno-stack-protector -fshort-wchar -Wall -Wextra -Werror \
        -c "$here/windows_d3dcompiler.c" -o "$tmp/probe.obj"
    lld-link "/machine:$3" /nodefaultlib /entry:mainCRTStartup /subsystem:console "/out:$4" \
        "$tmp/probe.obj" "$tmp/kernel32.lib" "$tmp/version.lib"
}
build i386 i686-pc-windows-msvc x86 "$1"
build i386:x86-64 x86_64-pc-windows-msvc x64 "$2"
