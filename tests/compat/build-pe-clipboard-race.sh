#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: bash tests/compat/build-pe-clipboard-race.sh OUTPUT_DIRECTORY
# Disposable offline guest only. See windows_clipboard_race.c for commands.
set -euo pipefail
out=${1:?output directory}
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess CreateThread WaitForSingleObject GetExitCodeThread CloseHandle \
    CreateEventW OpenEventW SetEvent ResetEvent CreateProcessW GetExitCodeProcess TerminateProcess \
    GetModuleFileNameW GetCommandLineW Sleep WriteFile GetStdHandle GetModuleHandleW \
    GlobalAlloc GlobalSize GlobalLock GlobalUnlock GetTickCount GetLastError
library user32 WxeClipboardText WxeClipboardSequenceNumber CreateWindowExW DestroyWindow \
    GetClipboardSequenceNumber OpenClipboard EmptyClipboard GetClipboardData SetClipboardData CloseClipboard
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fshort-wchar -fno-stack-protector \
    -Wall -Wextra -Werror -c "$here/windows_clipboard_race.c" -o "$work/probe.obj"
lld-link /machine:x64 /nodefaultlib /entry:entry /subsystem:console \
    /out:"$out/race64.exe" "$work/probe.obj" "$work/kernel32.lib" "$work/user32.lib"
