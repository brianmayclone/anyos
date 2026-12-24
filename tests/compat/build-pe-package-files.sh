#!/bin/sh
# SPDX-License-Identifier: MIT
# build-pe-package-files.sh OUT.exe
set -eu
out=${1:?output executable}
source=$(dirname "$0")/windows_package_files.c
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
{ printf 'LIBRARY kernel32.dll\nEXPORTS\n'; sed -n 's/^API .*__stdcall \([A-Za-z]*\)(.*/\1/p' "$source"; } >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$source" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" "$work/kernel32.lib"
