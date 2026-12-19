#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS CreateProcessW GetCommandLineW WaitForSingleObject GetExitCodeProcess CloseHandle ExitProcess >"$work/kernel32.def"
lld-link /lib /machine:x64 /def:"$work/kernel32.def" /out:"$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_tasks.c" -o "$work/tasks.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/tasks.obj" "$work/kernel32.lib"
