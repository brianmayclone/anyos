#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-compute-calls.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
declare -A names=(
    [kernel32]="ExitProcess GetLastError SetLastError CloseHandle GetNumaProcessorNode CreateFileMappingNumaA OpenFileMappingA
        CreateFileA WriteFile ReadFile DeleteFileA ReplaceFileA"
    [advapi32]="LookupAccountNameA"
    [ntdll]="RtlConvertSidToUnicodeString RtlFreeUnicodeString"
)
for dll in "${!names[@]}"; do
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS ${names[$dll]} >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_compute_calls.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$1" "$work/test.obj" "$work"/*.lib
