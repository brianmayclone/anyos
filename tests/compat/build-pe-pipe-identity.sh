#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-pipe-identity.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # TRIPLE MACHINE DLLTOOL OUT, export names with their argument bytes
    local triple=$1 machine=$2 tool=$3 out=$4 dll export name
    declare -A exports=(
        [kernel32]="ExitProcess@4 GetLastError@0 CloseHandle@4 CreateNamedPipeW@32 CreateFileW@28 ConnectNamedPipe@8 DisconnectNamedPipe@4 WriteFile@20 ReadFile@20"
        [advapi32]="ImpersonateNamedPipeClient@4 RevertToSelf@0 OpenProcessToken@12 OpenThreadToken@16 GetTokenInformation@20 SetTokenInformation@16 DuplicateTokenEx@24 SetThreadToken@8 EqualSid@8 ConvertStringSecurityDescriptorToSecurityDescriptorW@16 ConvertStringSidToSidW@8"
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
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_pipe_identity.c" -o "$work/$machine.obj"
    lld-link "/machine:$machine" /nodefaultlib /entry:start /subsystem:console /timestamp:0 /safeseh:no \
        "/out:$out" "$work/$machine.obj" "${libs[@]}"
}
build i686-pc-windows-msvc x86 i386 "$1"
build x86_64-pc-windows-msvc x64 i386:x86-64 "$2"
