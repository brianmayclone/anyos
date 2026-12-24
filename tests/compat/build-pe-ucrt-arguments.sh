#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetModuleFileNameW CreateProcessW WaitForSingleObject \
    GetExitCodeProcess ExitProcess >"$work/kernel32.def"
printf '%s\n' 'LIBRARY api-ms-win-crt-runtime-l1-1-0.dll' EXPORTS _configure_narrow_argv _configure_wide_argv \
    __p___argc __p___argv __p___wargv >"$work/ucrt.def"
for lib in kernel32 ucrt; do llvm-dlltool -m i386:x86-64 -d "$work/$lib.def" -l "$work/$lib.lib"; done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_ucrt_arguments.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/test.obj" "$work/kernel32.lib" "$work/ucrt.lib"
