#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-path-cch.sh OUT.exe (PE32+)
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src=$(dirname "$0")/windows_path_cch.c
library() { # dll names...
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$1.def" -l "$work/$1.lib"
}
library kernel32 ExitProcess LocalFree
mapfile -t names < <(sed -n 's/^API [a-z]* \(Path[A-Za-z]*\)(.*/\1/p' "$src")
library api-ms-win-core-path-l1-1-0 "${names[@]}"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -fshort-wchar -Wall -Wextra -Werror -c "$src" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$1" "$work"/*.obj "$work"/*.lib
