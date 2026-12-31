#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-crt-env32.sh OUTPUT.exe
set -euo pipefail
out=${1:?expected a PE32 output path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 SetEnvironmentVariableW@8 >"$work/k.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
printf '%s\n' 'LIBRARY api-ms-win-crt-environment-l1-1-0.dll' EXPORTS _wgetenv_s getenv_s >"$work/env.def"
llvm-dlltool -m i386 -d "$work/env.def" -l "$work/env.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_crt_env32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$out" "$work/client.obj" "$work"/*.lib
