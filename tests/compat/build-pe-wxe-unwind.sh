#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-wxe-unwind.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
declare -A names=(
    [kernel32]="ExitProcess RaiseException EnumSystemLocalesW"
    [vcruntime140]="__C_specific_handler"
    [rpcrt4]="RpcRaiseException"
)
for dll in "${!names[@]}"; do
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS ${names[$dll]} >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -fms-extensions -funwind-tables -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_wxe_unwind.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work"/{kernel32,rpcrt4,vcruntime140}.lib
