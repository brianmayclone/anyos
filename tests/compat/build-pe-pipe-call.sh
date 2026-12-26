#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-pipe-call.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # TRIPLE MACHINE DLLTOOL OUT, export names with their argument bytes
    local triple=$1 machine=$2 tool=$3 out=$4 dll export name
    declare -A exports=(
        [kernel32]="ExitProcess@4 GetLastError@0 CloseHandle@4 CreateNamedPipeW@32 CreateFileW@28 ConnectNamedPipe@8 CreateEventW@16 DisconnectNamedPipe@4 WriteFile@20 ReadFile@20 FlushFileBuffers@4 CreateThread@24 WaitForSingleObject@8 CallNamedPipeW@28 CallNamedPipeA@28 GetNamedPipeClientComputerNameW@12"
        [shlwapi]="StrTrimW@8"
        [advapi32]="InitializeSecurityDescriptor@8 SetSecurityDescriptorSacl@16 GetSecurityDescriptorSacl@16"
    )
    local libs=()
    for dll in "${!exports[@]}"; do
        printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll" >"$work/$dll.def"
        for export in ${exports[$dll]}; do
            name=$export
            [ "$machine" = x86 ] || name=${export%@*}
            echo "$name" >>"$work/$dll.def"
        done
        llvm-dlltool -m "$tool" -k -d "$work/$dll.def" -l "$work/$dll.$machine.lib"
        libs+=("$work/$dll.$machine.lib")
    done
    clang --target="$triple" -fms-extensions -fshort-wchar -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_pipe_call.c" -o "$work/$machine.obj"
    lld-link "/machine:$machine" /nodefaultlib /entry:start /subsystem:console /timestamp:0 /safeseh:no \
        "/out:$out" "$work/$machine.obj" "${libs[@]}"
}
build i686-pc-windows-msvc x86 i386 "$1"
build x86_64-pc-windows-msvc x64 i386:x86-64 "$2"
