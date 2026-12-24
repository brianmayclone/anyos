#!/bin/sh
# SPDX-License-Identifier: MIT
# build-pe-storage64.sh OUT.exe
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
def() {
    dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
def kernel32 ExitProcess GlobalSize GetFileAttributesW DeleteFileW
def ole32 StgCreateDocfile StgOpenStorage StgCreateStorageEx StgOpenStorageEx StgCreateDocfileOnILockBytes \
    StgOpenStorageOnILockBytes CreateILockBytesOnHGlobal GetHGlobalFromILockBytes WriteFmtUserTypeStg \
    ReadFmtUserTypeStg SetConvertStg GetConvertStg WriteClassStg ReadClassStg CoTaskMemFree
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_storage64.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
