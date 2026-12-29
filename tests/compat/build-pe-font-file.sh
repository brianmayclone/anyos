#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-font-file.sh OUT32 OUT64
set -euo pipefail
out32=${1:?PE32 output}
out64=${2:?PE32+ output}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 cpu=$2 link=$3 out=$4
    shift 4
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${@:1:5}" >"$work/k.def"
    printf '%s\n' 'LIBRARY gdi32.dll' EXPORTS "${@:6}" >"$work/g.def"
    for dll in k g; do
        llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$cpu-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_font_file.c" -o "$work/client.obj"
    lld-link /machine:"$link" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out" "$work/client.obj" "$work/k.lib" "$work/g.lib"
}
build i386 i686 x86 "$out32" CreateFileW@28 ReadFile@20 CloseHandle@4 ExitProcess@4 GetCommandLineW@0 \
    AddFontResourceExW@12 RemoveFontResourceExW@12 CreateCompatibleDC@4 CreateFontW@56 SelectObject@8 \
    GetFontData@20 DeleteObject@4 DeleteDC@4
build i386:x86-64 x86_64 x64 "$out64" CreateFileW ReadFile CloseHandle ExitProcess GetCommandLineW \
    AddFontResourceExW RemoveFontResourceExW CreateCompatibleDC CreateFontW SelectObject \
    GetFontData DeleteObject DeleteDC
