#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-invalid-parameter32.sh DIRECTORY
set -euo pipefail
out=${1:?expected an output directory}
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryA@4 GetProcAddress@8 CreateThread@24 \
    WaitForSingleObject@8 GetExitCodeThread@8 CloseHandle@4 GetStdHandle@4 WriteFile@20 >"$work/k.def"
printf '%s\n' 'LIBRARY api-ms-win-crt-runtime-l1-1-0.dll' EXPORTS \
    _set_invalid_parameter_handler _get_invalid_parameter_handler \
    _set_thread_local_invalid_parameter_handler _get_thread_local_invalid_parameter_handler \
    _invalid_parameter _invalid_parameter_noinfo _invalid_parameter_noinfo_noreturn _invoke_watson >"$work/crt.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
llvm-dlltool -m i386 -d "$work/crt.def" -l "$work/crt.lib"
build() {
    clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
        -Wall -Wextra -Werror -DFATAL="$2" -c "$(dirname "$0")/windows_invalid_parameter32.c" -o "$work/client.obj"
    lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
        /out:"$out/$1.exe" "$work/client.obj" "$work/k.lib" "$work/crt.lib"
}
build invalid32 0
build invalidend32 1
build watson32 2
build unset32 3
