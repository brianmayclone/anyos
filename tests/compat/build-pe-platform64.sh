#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-platform64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS LoadLibraryA GetProcAddress GetLastError GetCurrentProcess \
    VirtualProtect CreateProcessW WaitForSingleObject GetExitCodeProcess CloseHandle GetModuleFileNameW \
    GetCommandLineW ExitProcess >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fshort-wchar -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_platform64.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" "$work/kernel32.lib"
