#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-web-http.sh PE32+.exe, needs winhttp_server.py on the host
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
declare -A names=(
    [kernel32]="ExitProcess Sleep GetTickCount GetCommandLineW"
    [combase]="RoInitialize RoGetActivationFactory RoActivateInstance WindowsCreateString WindowsDeleteString WindowsGetStringRawBuffer"
)
for dll in "${!names[@]}"; do
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS ${names[$dll]} >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fshort-wchar -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Wno-unused-const-variable -Werror -c "$(dirname "$0")/windows_web_http.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work"/{kernel32,combase}.lib
