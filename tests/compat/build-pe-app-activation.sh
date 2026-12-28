#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-app-activation.sh [OUT64]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess Sleep GetCommandLineW GetModuleFileNameW CreateProcessW TerminateProcess CreateEventW GetCurrentThread GetThreadTimes)
user32=(RegisterClassW CreateWindowExW DefWindowProcW PeekMessageW DispatchMessageW ShowWindow MsgWaitForMultipleObjectsEx)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 user32; do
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
        -c "$(dirname "$0")/windows_app_activation.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/user32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 start "${1:-appact64.exe}"
