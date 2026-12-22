#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    local kernel=(ExitProcess@4 GetCurrentProcessId@0 GetTempFileNameW@16 CreateFileW@28 CloseHandle@4 DeleteFileW@4 ReadFile@20 WriteFile@20)
    local registry=(RegOpenKeyExW@20 RegCloseKey@4 RegSetValueExW@24 RegQueryValueExW@24 RegQueryValueW@16 RegQueryValueA@16 RegDeleteValueW@8 RegCreateKeyExW@36 RegDeleteKeyW@8 RegDeleteKeyExW@16)
    if [[ $machine == x64 ]]; then
        kernel=("${kernel[@]%@*}" CreateEventW WaitForSingleObject)
        registry=("${registry[@]%@*}" RegNotifyChangeKeyValue)
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${kernel[@]}" >"$work/kernel32.def"
    printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS "${registry[@]}" >"$work/advapi32.def"
    for dll in kernel32 advapi32; do
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_registry_handles.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out" "$work/test.obj" "$work/kernel32.lib" "$work/advapi32.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
