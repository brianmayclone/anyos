#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-open-page.sh OUT64 OUT32
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 out=$3 prefix=$4 kill=$5
    shift 5
    printf '%s\n' "LIBRARY kernel32.dll" EXPORTS "ExitProcess$1" "GetLastError$2" "GetCommandLineA$2" >"$work/k.def"
    printf '%s\n' "LIBRARY shell32.dll" EXPORTS "ShellExecuteW$3" "ShellExecuteA$3" >"$work/s.def"
    llvm-dlltool $kill -m "$machine" -d "$work/k.def" -l "$work/k.lib"
    llvm-dlltool $kill -m "$machine" -d "$work/s.def" -l "$work/s.lib"
    clang --target="$target" -Os -ffreestanding -fno-stack-protector -fno-builtin -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_open_page.c" -o "$work/t.obj"
    lld-link /nodefaultlib /safeseh:no "/entry:entry" /subsystem:windows "/out:$out" "$work/t.obj" "$work/k.lib" "$work/s.lib"
}
build i386:x86-64 x86_64-pc-windows-msvc "${1:-page64.exe}" "" "" "" "" ""
build i386 i686-pc-windows-msvc "${2:-page32.exe}" _ -k @4 @0 @24
