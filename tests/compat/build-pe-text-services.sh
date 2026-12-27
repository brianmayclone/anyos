#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-text-services.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4)
user32=(CreateWindowExW:48 DestroyWindow:4 SetFocus:4 GetKeyboardLayout:4)
msctf=(TF_CreateThreadMgr:4 TF_GetThreadMgr:4)
ole32=(CoInitializeEx:8 CoCreateInstance:20 CoTaskMemFree:4)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 user32 msctf ole32; do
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
        -c "$(dirname "$0")/windows_text_services.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/user32.lib" "$work/msctf.lib" "$work/ole32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 mainCRTStartup "${1:-textservices64.exe}"
build i686-pc-windows-msvc i386 x86 mainCRTStartup "${2:-textservices32.exe}"
