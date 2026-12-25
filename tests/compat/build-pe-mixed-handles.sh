#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-mixed-handles.sh [FOLDER]
# Run "mix32.exe C:\mix64.exe" and "mix64.exe C:\mix32.exe" with the other
# program at that path. Both end with 0.
set -euo pipefail
out=${1:-.}
source=$(dirname "$0")/windows_mixed_handles.c
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names="CreateProcessW@40 GetCommandLineW@0 GetCurrentProcessId@0 OpenProcess@12 WaitForSingleObject@8 CloseHandle@4
    CreateEventW@16 SetEvent@4 GetLastError@0 GetExitCodeProcess@8 DuplicateHandle@28 CreateFileMappingW@24
    MapViewOfFile@20 CreatePipe@16 ReadFile@20 WriteFile@20 ExitProcess@4"
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS $names >"$work/32.def"
sed 's/@.*//' "$work/32.def" >"$work/64.def"
for bits in 32 64; do
    [ $bits = 32 ] && cpu=i686 kind=i386 machine=x86 || cpu=x86_64 kind=i386:x86-64 machine=x64
    llvm-dlltool -m $kind -k -d "$work/$bits.def" -l "$work/$bits.lib"
    clang --target=$cpu-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$source" -o "$work/$bits.obj"
    lld-link /machine:$machine /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
        /out:"$out/mix$bits.exe" "$work/$bits.obj" "$work/$bits.lib"
done
