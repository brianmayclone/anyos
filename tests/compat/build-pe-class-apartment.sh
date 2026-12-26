#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-class-apartment.sh DIRECTORY
# Writes class-apartment64.exe, class-apartment32.exe and the DLL of each.
# Keep both files of a width in one directory of the guest. Expected exit 0.
set -euo pipefail
mkdir -p "${1:?output directory}"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)/windows_class_apartment.c
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4 Sleep:4 GetCurrentThreadId:0 CreateThread:24 WaitForSingleObject:8 GetExitCodeThread:8 GetModuleFileNameW:12)
user32=(PeekMessageW:20)
ole32=(CoInitializeEx:8 CoUninitialize:0 CoGetApartmentType:8 CoGetClassObject:20 CoCreateInstance:20 CoWaitForMultipleHandles:20)
advapi32=(RegCreateKeyExW:36 RegSetValueExW:24 RegCloseKey:4 RegDeleteTreeW:8)
build() {
    local width=$1 triple=$2 machine=$3 link=$4 main=$5 dllmain=$6 get=$7 dll item libs=()
    for dll in kernel32 user32 ole32 advapi32; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$link" = x86 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
        libs+=("$work/$dll.lib")
    done
    local flags=(--target="$triple" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin
        -Wall -Wextra -Werror -Wno-unused-const-variable -Wno-unused-function -Wno-deprecated-non-prototype -Wno-strict-prototypes)
    clang "${flags[@]}" -c "$src" -o "$work/main.obj"
    clang "${flags[@]}" -DSERVER -c "$src" -o "$work/server.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /dll /entry:"$dllmain" /export:DllGetClassObject="$get" \
        /implib:"$work/server.lib" /out:"$out/class-apartment-server$width.dll" "$work/server.obj" "${libs[@]}"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$main" /subsystem:console \
        /out:"$out/class-apartment$width.exe" "$work/main.obj" "${libs[@]}"
}
build 64 x86_64-pc-windows-msvc i386:x86-64 x64 mainCRTStartup DllMain DllGetClassObject
build 32 i686-pc-windows-msvc i386 x86 mainCRTStartup DllMain@12 _DllGetClassObject@12
