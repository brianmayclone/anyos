#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-crt-diagnostic32.sh OUTPUT.exe
set -euo pipefail
out=${1:?expected a PE32 output path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 DeleteFileA@4 GetCommandLineA@0 \
    GetModuleFileNameA@12 CreateProcessA@40 WaitForSingleObject@8 GetExitCodeProcess@8 CloseHandle@4 >"$work/k.def"
printf '%s\n' 'LIBRARY api-ms-win-crt-runtime-l1-1-0.dll' EXPORTS _wassert perror _errno >"$work/runtime.def"
printf '%s\n' 'LIBRARY api-ms-win-crt-stdio-l1-1-0.dll' EXPORTS __acrt_iob_func fopen freopen fread fclose >"$work/io.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
llvm-dlltool -m i386 -d "$work/runtime.def" -l "$work/runtime.lib"
llvm-dlltool -m i386 -d "$work/io.def" -l "$work/io.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_crt_diagnostic32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$out" "$work/client.obj" "$work"/*.lib
