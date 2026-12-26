#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-apartment-call.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4 Sleep:4 GetCurrentThreadId:0 CreateThread:24 WaitForSingleObject:8 GetExitCodeThread:8)
user32=(PeekMessageW:20)
ole32=(CoInitializeEx:8 CoUninitialize:0 CoGetObjectContext:8 CoGetContextToken:4 CoGetMarshalSizeMax:24 CoMarshalInterThreadInterfaceInStream:12
    CoGetInterfaceAndReleaseStream:12 CoReleaseMarshalData:4
    CoRegisterClassObject:20 CoRevokeClassObject:4)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 user32 ole32; do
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
        -c "$(dirname "$0")/windows_apartment_call.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/user32.lib" "$work/ole32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 mainCRTStartup "${1:-apartment64.exe}"
build i686-pc-windows-msvc i386 x86 mainCRTStartup "${2:-apartment32.exe}"
