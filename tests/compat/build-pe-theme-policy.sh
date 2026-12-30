#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the PE32+ theme policy probe without a Windows SDK.
set -euo pipefail
out=${1:?PE64 output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 ExitProcess GetLastError LoadLibraryW GetProcAddress
imports user32 CreateWindowExW DestroyWindow
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_theme_policy.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /timestamp:0 /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/test.obj" "$work"/*.lib
