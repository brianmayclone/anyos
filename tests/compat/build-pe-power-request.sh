#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-power-request.sh OUT32 OUT64
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel=(ExitProcess@4 GetLastError@0 CloseHandle@4 PowerCreateRequest@4 PowerSetRequest@8 PowerClearRequest@8
    SetThreadExecutionState@4 CreateThread@24 WaitForSingleObject@8 GetExitCodeThread@8 Sleep@4 GetCommandLineW@0)
build() { # machine triple linker out
    local dll names
    for dll in kernel32; do
        names=("${kernel[@]}")
        [ "$3" = x64 ] && names=("${names[@]%@*}")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${names[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$1" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$2" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_power_request.c" -o "$work/test.obj"
    lld-link /machine:"$3" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$4" "$work"/{test.obj,kernel32.lib}
}
build i386 i686-pc-windows-msvc x86 "${1:-power32.exe}"
build i386:x86-64 x86_64-pc-windows-msvc x64 "${2:-power64.exe}"
