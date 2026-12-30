#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Run both programs in a disposable guest. Expect exit 0 from each.
set -euo pipefail
mkdir -p "${1:?output directory}"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
printf '%s\n' ExitProcess@4 GetModuleHandleW@4 >kernel32
printf '%s\n' SystemParametersInfoW@16 GetWindowRect@8 DestroyWindow@4 CreateDialogIndirectParamW@20 >user32
for width in 32 64; do
    machine=i386 target=i686 link=x86 names=(cat)
    [ $width = 32 ] || machine=i386:x86-64 target=x86_64 link=x64 names=(sed 's/@.*//')
    for lib in kernel32 user32; do
        { printf '%s\n' "LIBRARY $lib.dll" EXPORTS; "${names[@]}" <$lib; } >$lib.def
        llvm-dlltool -m $machine -k -d $lib.def -l $lib.lib
    done
    clang --target=$target-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$src/windows_dialog_center.c" -o main.obj
    lld-link /machine:$link /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out/center$width.exe" main.obj kernel32.lib user32.lib
done
