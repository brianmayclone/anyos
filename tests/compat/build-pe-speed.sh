#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-speed.sh OUT64
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
here=$(dirname "$0")
names=$(sed -n 's/^API(.*) \([A-Za-z]*\)(.*/\1/p' "$here/windows_speed.c")
for dll in kernel32 advapi32; do
    { printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
      if [ $dll = advapi32 ]; then grep ^Reg <<<"$names"; else grep -v ^Reg <<<"$names"; fi; } >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin \
    -Wall -Wextra -Werror -c "$here/windows_speed.c" -o "$work/test.obj"
lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/test.obj" "$work/kernel32.lib" "$work/advapi32.lib"
