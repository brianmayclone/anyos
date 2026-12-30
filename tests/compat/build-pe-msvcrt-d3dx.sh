#!/bin/sh
# SPDX-License-Identifier: MIT
# Build the 64-bit probe for the parts of msvcrt.dll that D3DX uses. Expect exit 0.
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY msvcrt.dll' EXPORTS '"??2@YAPEAX_K@Z"' '"??3@YAXPEAX@Z"' '__pioinfo DATA' '__badioinfo DATA' \
    isleadbyte _strdate _strtime >"$work/msvcrt.def"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess >"$work/kernel32.def"
for dll in msvcrt kernel32; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_msvcrt_d3dx.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
