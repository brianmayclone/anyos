#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess FindResourceW LoadResource LockResource SizeofResource >"$tmp/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
# One named item precedes a large sorted table with a hole at 32768.
awk 'BEGIN {
    print "LABEL RCDATA { 7 }"
    for (i=1; i<=48384; i++)
        if (i != 32768) print i " RCDATA { " i " }"
}' >"$tmp/large.rc"
llvm-rc /fo "$tmp/large.res" "$tmp/large.rc"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_resources_large.c" -o "$tmp/large.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$1" "$tmp/large.obj" "$tmp/large.res" "$tmp/kernel32.lib"
