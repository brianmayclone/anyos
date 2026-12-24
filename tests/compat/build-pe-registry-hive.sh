#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-registry-hive.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
source=${HIVE_SOURCE:-$(dirname "$0")/windows_registry_hive.c}
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    local kernel=(ExitProcess@4 CreateFileW@28 ReadFile@20 WriteFile@20 CloseHandle@4 DeleteFileW@4 SetFilePointer@16 GetTickCount@0 FindFirstFileW@8 FindNextFileW@8 GetStdHandle@4)
    local registry=(RegOpenKeyExW@20 RegCloseKey@4 RegCreateKeyExW@36 RegSetValueExW@24 RegQueryValueExW@24
        RegEnumKeyExW@32 RegEnumValueW@32 RegQueryInfoKeyW@48 RegDeleteTreeW@8 RegDeleteKeyW@8 RegRestoreKeyW@12
        RegSaveKeyExW@16 RegCopyTreeW@12 RegRenameKey@12 RegSetKeyValueW@24 RegDeleteKeyValueW@12 RegOpenCurrentUser@8 RegFlushKey@4 RegLoadAppKeyW@20)
    if [[ $machine == x64 ]]; then
        kernel=("${kernel[@]%@*}")
        registry=("${registry[@]%@*}")
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${kernel[@]}" >"$work/kernel32.def"
    printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS "${registry[@]}" >"$work/advapi32.def"
    for dll in kernel32 advapi32; do
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$source" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work/kernel32.lib" "$work/advapi32.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
