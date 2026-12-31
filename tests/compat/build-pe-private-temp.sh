#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-private-temp.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names="ExitProcess@4 GetLastError@0 GetCurrentProcessId@0 GetTempPathW@8 CreateDirectoryW@8 RemoveDirectoryW@4 DeleteFileW@4
    CreateFileW@28 WriteFile@20 ReadFile@20 CloseHandle@4"
build() {
    local machine=$1 target=$2 arch=$3 out=$4 list=($names)
    [[ $machine == x64 ]] && list=("${list[@]%@*}")
    printf '%s\n' "LIBRARY kernel32.dll" EXPORTS "${list[@]}" >"$work/kernel32.def"
    llvm-dlltool -m "$arch" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_private_temp.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work/kernel32.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
