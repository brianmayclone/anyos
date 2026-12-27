#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-buffered-paint.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel="ExitProcess@4"
gdi="CreateCompatibleDC@4 CreateDIBSection@24 SelectObject@8 CreateSolidBrush@4"
user="FillRect@12"
theme="BufferedPaintInit@0 BufferedPaintUnInit@0 BeginBufferedPaint@20 EndBufferedPaint@8 BufferedPaintClear@8 BufferedPaintSetAlpha@12
    GetBufferedPaintBits@12 GetBufferedPaintDC@4 GetBufferedPaintTargetDC@4 GetBufferedPaintTargetRect@8"
build() { # link target machine out
    local pair list libraries=()
    for pair in kernel32:kernel gdi32:gdi user32:user uxtheme:theme; do
        list=${pair#*:}
        list=${!list}
        [[ $1 == x64 ]] && list=$(sed 's/@[0-9]*//g' <<<"$list")
        printf '%s\n' "LIBRARY ${pair%:*}.dll" EXPORTS $list >"$work/${pair%:*}.def"
        llvm-dlltool -m "$3" -k -d "$work/${pair%:*}.def" -l "$work/${pair%:*}.lib"
        libraries+=("$work/${pair%:*}.lib")
    done
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_buffered_paint.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$4" "$work/test.obj" "${libraries[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
