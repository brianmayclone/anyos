#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS Sleep@4 GetLastError@0 GetCommandLineW@0 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 CloseHandle@4 ExitProcess@4 >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS WaitForInputIdle@8 >"$work/user32.def"
llvm-dlltool -m i386 -k -d "$work/user32.def" -l "$work/user32.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_startup32.c" -o "$work/startup.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/startup.obj" "$work/kernel32.lib" "$work/user32.lib"
bash "$(dirname "$0")/build-pe-sent32.sh" "$(dirname "$1")/idlechild.exe" --idle
