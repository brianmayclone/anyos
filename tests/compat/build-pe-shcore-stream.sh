#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 GetLastError ExitProcess GlobalAlloc GlobalReAlloc GlobalLock GlobalUnlock GlobalSize GlobalFlags GlobalHandle GlobalFree
imports ole32 CreateStreamOnHGlobal GetHGlobalFromStream
imports api-ms-win-shcore-stream-winrt-l1-1-0 CreateRandomAccessStreamOverStream
imports shcore CreateStreamOverRandomAccessStream
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_shcore_stream.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$1" "$work/test.obj" "$work"/*.lib
