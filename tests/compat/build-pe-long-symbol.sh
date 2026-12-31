#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-long-symbol.sh LIBRARY.dll OUT32.exe, both for one directory
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf 'LIBRARY kernel32.dll\nEXPORTS\nExitProcess@4\n' >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
name=$(printf 'part_%03d_' $(seq 80))
compile=(clang --target=i686-pc-windows-msvc -Os -ffreestanding -Wall -Wextra -Werror "-DLONG=$name" -c "$(dirname "$0")/windows_long_symbol.c")
"${compile[@]}" -DLIBRARY -o "$work/library.obj"
"${compile[@]}" -o "$work/program.obj"
lld-link /machine:x86 /dll /nodefaultlib /safeseh:no /entry:start /out:"$1" /implib:"$work/library.lib" "$work/library.obj"
lld-link /machine:x86 /nodefaultlib /safeseh:no /entry:start /subsystem:console /out:"$2" \
    "$work/program.obj" "$work/library.lib" "$work/kernel32.lib"
