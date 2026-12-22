#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1; shift
    printf '%s\n' "LIBRARY $dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32.dll ExitProcess LoadLibraryA GetModuleHandleA GetProcAddress FreeLibrary GetLastError
library api-ms-win-core-file-l1-2-2.dll AreFileApisANSI
library api-ms-win-core-file-l1-1-0.dll FlushFileBuffers
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_api_set.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/test.obj" "$work"/*.lib
