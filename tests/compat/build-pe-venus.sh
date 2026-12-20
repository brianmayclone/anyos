#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess GetStdHandle WriteFile >"$work/kernel32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS WxeVenusCaps WxeVenusOpen WxeVenusInstanceVersion WxeVenusDevices WxeVenusTestQueue WxeVenusMap WxeVenusControl >"$work/user32.def"
for dll in kernel32 user32; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
out=$1
shift
source=windows_venus.c
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror "$@" -c "$(dirname "$0")/$source" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
    "$work/test.obj" "$work"/*.lib
