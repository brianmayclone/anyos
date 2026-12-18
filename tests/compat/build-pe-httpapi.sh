#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess >"$work/kernel32.def"
printf '%s\n' 'LIBRARY httpapi.dll' EXPORTS HttpInitialize HttpTerminate HttpCreateServerSession \
    HttpCreateUrlGroup HttpCreateRequestQueue HttpAddUrlToUrlGroup HttpCloseServerSession \
    HttpCloseUrlGroup HttpCloseRequestQueue HttpShutdownRequestQueue >"$work/httpapi.def"
for dll in kernel32 httpapi; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_httpapi.c" -o "$work/httpapi.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/httpapi.obj" "$work/kernel32.lib" "$work/httpapi.lib"
