#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    local kernel=(ExitProcess@4 VirtualProtect@16 GetModuleHandleW@4 GetProcAddress@8)
    local registry=(RegCreateKeyExW@36 RegOpenKeyExW@20 RegQueryValueExW@24 RegGetValueW@28 RegSetValueExW@24
        RegDeleteValueW@8 RegDeleteKeyW@8 RegEnumKeyExW@32 RegEnumValueW@32 RegQueryInfoKeyW@48 RegFlushKey@4 RegCloseKey@4)
    local nt=(NtOpenKey@12 NtCreateKey@28 NtQueryKey@20 NtEnumerateKey@24 NtEnumerateValueKey@24 NtQueryValueKey@24
        NtQueryMultipleValueKey@24 NtSetValueKey@24 NtDeleteValueKey@8 NtDeleteKey@4 NtFlushKey@4 NtRenameKey@8
        NtSetInformationKey@16 NtClose@4)
    if [[ $machine == x64 ]]; then
        kernel=("${kernel[@]%@*}" CloseHandle CreateFileW)
        registry=("${registry[@]%@*}")
        nt=("${nt[@]%@*}" NtDuplicateObject NtQueryObject NtOpenKeyTransacted NtCreateKeyTransacted)
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${kernel[@]}" >"$work/kernel32.def"
    printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS "${registry[@]}" >"$work/advapi32.def"
    printf '%s\n' 'LIBRARY ntdll.dll' EXPORTS "${nt[@]}" >"$work/ntdll.def"
    printf '%s\n' 'LIBRARY ktmw32.dll' EXPORTS CreateTransaction CommitTransaction >"$work/ktmw32.def"
    for dll in kernel32 advapi32 ntdll ktmw32; do
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_nt_keys.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out" "$work/test.obj" "$work/kernel32.lib" "$work/advapi32.lib" "$work/ntdll.lib" \
        $([[ $machine == x64 ]] && echo "$work/ktmw32.lib")
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
