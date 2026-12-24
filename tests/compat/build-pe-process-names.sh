#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-process-names.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names=(ExitProcess@4 GetLastError@0 GetCommandLineW@0 Sleep@4 CloseHandle@4 TerminateProcess@8 OpenProcess@12
    GetCurrentProcessId@0 CreateProcessW@40 K32GetProcessImageFileNameW@12 K32GetModuleFileNameExW@16
    QueryFullProcessImageNameW@16 QueryFullProcessImageNameA@16)
build() { # machine target arch out
    local list=("${names[@]}")
    [[ $1 == x64 ]] && list=("${list[@]%@*}")
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${list[@]}" >"$work/k.def"
    llvm-dlltool -m "$3" -k -d "$work/k.def" -l "$work/k.lib"
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_process_names.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$4" "$work"/{test.obj,k.lib}
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
