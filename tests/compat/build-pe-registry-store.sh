#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-registry-store.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4 GetCommandLineW:0 GetStdHandle:4 WriteFile:20 CreateFileW:28 MoveFileExW:12 SetFilePointerEx:20 SetEndOfFile:4 CloseHandle:4 DeleteFileW:4 GetLastError:0)
advapi32=(RegOpenKeyExW:20 RegCreateKeyExW:36 RegCloseKey:4 RegFlushKey:4 RegSetValueExW:24 RegQueryValueExW:24 RegDeleteValueW:8 RegDeleteTreeW:8 RegRenameKey:12 RegEnumKeyExW:32 RegEnumValueW:32 RegQueryInfoKeyW:48)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 advapi32; do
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
        -c "$(dirname "$0")/windows_registry_store.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/advapi32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 entry "${1:-regstore64.exe}"
build i686-pc-windows-msvc i386 x86 entry "${2:-regstore32.exe}"
