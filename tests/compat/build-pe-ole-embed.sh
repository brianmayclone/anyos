#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess
library ole32 OleInitialize OleUninitialize CoTaskMemFree OleSetContainedObject OleRun OleIsRunning OleLockRunning \
    CoLockObjectExternal OleDraw OleRegGetMiscStatus OleRegGetUserType OleRegEnumVerbs CoGetTreatAsClass \
    CreateOleAdviseHolder CreateDataAdviseHolder
library advapi32 RegCreateKeyExW RegSetValueExW RegCloseKey
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_ole_embed.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/test.obj" "$work/"*.lib
