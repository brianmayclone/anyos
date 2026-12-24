#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-coreclr.sh OUTPUT.exe (run it under the name coreclr.exe)
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src=$(dirname "$0")/windows_coreclr.c
declare -A names=(
    [ntdll]="NtCreateFile NtQueryDirectoryFile NtQueryInformationFile RtlInstallFunctionTableCallback RtlDeleteFunctionTable"
    [ucrtbase]="_aligned_malloc _aligned_free sinh tanh acosh fma"
    [advapi32]="OpenProcessToken GetTokenInformation"
    [vcruntime140]="__C_specific_handler"
)
# Everything else is part of kernel32.
other=" ${names[*]} "
names[kernel32]=$(sed -n 's/__declspec(noreturn) //; /^API /p' "$src" | grep -oP '^API .*?\b\K\w+(?=\()' | while read -r n; do
    [[ $other == *" $n "* ]] || echo "$n"; done | sort -u | tr '\n' ' ')
for dll in "${!names[@]}"; do
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS ${names[$dll]} >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -fms-extensions -Xclang -funwind-tables=2 -O1 -ffreestanding -fno-builtin \
    -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror -c "$src" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$1" "$work"/*.obj "$work"/*.lib
