#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-end-code.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
k=(ExitProcess@4 GetCommandLineW@0 GetModuleFileNameW@12 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 CreateThread@24
    VirtualAlloc@16 VirtualProtect@16 AddVectoredExceptionHandler@8 RaiseException@16 Sleep@4)
library() { # machine arch dll names...
    local machine=$1 arch=$2 dll=$3
    shift 3
    local list=("$@")
    [[ $machine == x64 ]] && list=("${list[@]%@*}")
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
    llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build() { # machine target arch out
    library "$1" "$3" kernel32 "${k[@]}"
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_end_code.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$4" \
        "$work"/{test.obj,kernel32.lib}
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
