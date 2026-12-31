#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
def() {
    dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
def kernel32 ExitProcess@4 CreateFileW@28 ReadFile@20 CloseHandle@4 GetFileAttributesW@4 GetLastError@0 DeleteFileW@4
def ole32 StgCreateDocfile@16 CreateILockBytesOnHGlobal@12 GetHGlobalFromILockBytes@8 \
    StgIsStorageILockBytes@4 StgCreateDocfileOnILockBytes@16 StgOpenStorageOnILockBytes@24
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_storage32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
