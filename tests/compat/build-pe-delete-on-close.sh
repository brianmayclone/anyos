#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-delete-on-close.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS CreateFileW WriteFile DuplicateHandle CloseHandle GetFileAttributesW GetLastError \
    GetCommandLineW GetModuleFileNameW CreateProcessW WaitForSingleObject GetExitCodeProcess ExitProcess >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_delete_on_close.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work/kernel32.lib"
