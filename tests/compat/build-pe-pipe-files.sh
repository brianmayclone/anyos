#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-pipe-files.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4 GetLastError:0 CloseHandle:4 CreateNamedPipeW:32 CreateFileW:28 GetFileAttributesW:4
    GetFileAttributesExW:12 FindFirstFileW:8 FindNextFileW:8 FindClose:4 LocalFree:4)
advapi32=(ConvertStringSecurityDescriptorToSecurityDescriptorW:16 ConvertSecurityDescriptorToStringSecurityDescriptorW:20
    ConvertSecurityDescriptorToStringSecurityDescriptorA:20)
ntdll=(NtQueryDirectoryFile:44)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 advapi32 ntdll; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$link" = x86 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$triple" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_pipe_files.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/advapi32.lib" "$work/ntdll.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 mainCRTStartup "${1:-pipefiles64.exe}"
build i686-pc-windows-msvc i386 x86 mainCRTStartup "${2:-pipefiles32.exe}"
