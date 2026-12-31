#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-netlist.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4 dll
    declare -A names=(
        [kernel32]="ExitProcess@4 Sleep@4"
        [ole32]="CoInitializeEx@8 CoUninitialize@0 CoCreateInstance@20"
        [iphlpapi]="ConvertInterfaceGuidToLuid@8 ConvertInterfaceLuidToGuid@8 ConvertInterfaceIndexToLuid@8 ConvertInterfaceLuidToIndex@8 GetIfEntry2@4 GetIfEntry@4 GetIfTable@12"
        [wininet]="InternetGetConnectedState@8"
    )
    for dll in "${!names[@]}"; do
        local list=(${names[$dll]})
        [[ $machine == x64 ]] && list=("${list[@]%@*}")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_netlist.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work"/{kernel32,ole32,iphlpapi,wininet}.lib
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
