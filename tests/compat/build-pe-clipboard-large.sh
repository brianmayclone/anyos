#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: ANYELF=/path/to/anyelf bash build-pe-clipboard-large.sh OUTPUT
# Install in /System/bin of a disposable guest. Run each step in a new process.
# W32/W64 = wxe run /System/bin/large32.exe or large64.exe. N = largenative.
# N pa, W32 ga, W64 ga, W32 pb, N gb, W64 gb, W64 pc, N gc, W32 gc.
# W32 px, N gc, W64 px, N gc (over-limit writes must leave c intact).
# W32 pd, N gd, W64 gd (maximum ASCII). Every step must exit 0.
set -euo pipefail
out=${1:?output directory}
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
build() {
    local target=$1 arch=$2 machine=$3 bits=$4
    library() {
        local dll=$1
        shift
        local names=("$@")
        if [[ $bits == 64 ]]; then names=("${names[@]%@*}"); fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${names[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    }
    library kernel32 GlobalAlloc@8 GlobalLock@4 GlobalUnlock@4 GlobalSize@4 GlobalFree@4 \
        GetModuleHandleW@4 GetCommandLineW@0 ExitProcess@4
    library user32 CreateWindowExW@48 DestroyWindow@4 OpenClipboard@4 CloseClipboard@0 \
        EmptyClipboard@0 SetClipboardData@8 GetClipboardData@4
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fshort-wchar -fno-stack-protector \
        -Wall -Wextra -Werror -c "$here/windows_clipboard_large.c" -o "$work/probe.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:entry /subsystem:console \
        /out:"$out/large$bits.exe" "$work/probe.obj" "$work/kernel32.lib" "$work/user32.lib"
}
build i686 i386 x86 32
build x86_64 i386:x86-64 x64 64
bash "$here/build-native-window.sh" largenative native_clipboard_large.rs "$out/largenative"
