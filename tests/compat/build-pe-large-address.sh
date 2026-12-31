#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-large-address.sh LARGE32 SMALL32
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS VirtualAlloc@16 VirtualFree@12 VirtualQuery@12 GetSystemInfo@4 \
    GlobalMemoryStatusEx@4 ExitProcess@4 >"$tmp/kernel.def"
llvm-dlltool -m i386 -k -d "$tmp/kernel.def" -l "$tmp/kernel.lib"
printf '%s\n' 'LIBRARY NTDLL.dll' EXPORTS NtQuerySystemInformation@16 >"$tmp/nt.def"
llvm-dlltool -m i386 -k -d "$tmp/nt.def" -l "$tmp/nt.lib"
build() {
    clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        "-DLARGE=$1" -c "$(dirname "$0")/windows_large_address.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console "$2" /out:"$3" "$tmp/test.obj" "$tmp/kernel.lib" "$tmp/nt.lib"
}
build 1 /largeaddressaware "$1"
build 0 /largeaddressaware:no "$2"
