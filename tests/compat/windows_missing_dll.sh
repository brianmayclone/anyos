#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: windows_missing_dll.sh NEW_DIR
# Run direct.exe and chain.exe in each directory with wxe. Both controls exit
# zero. Both missing cases must name probe3002.dll and fail with 0xc0000135.
# system.exe imports Windows libraries that anyOS lacks and always exits zero.
set -euo pipefail
source=$(dirname "$0")/windows_missing_dll.c
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4 exit_name=ExitProcess
    local compile=(clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector
                   -Wall -Wextra -Werror -c "$source" -o "$work/test.obj")
    local link=(lld-link /machine:"$machine" /nodefaultlib /timestamp:0 "$work/test.obj")
    mkdir -p "$out/control"
    mkdir "$out/missing"  # Never reuse a directory that could contain a stale DLL.
    if [[ $machine == x86 ]]; then exit_name=ExitProcess@4; fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "$exit_name" >"$work/kernel32.def"
    llvm-dlltool -m "$arch" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"

    "${compile[@]}" -DLEAF
    "${link[@]}" /dll /noentry /base:0x12000000 /out:"$out/control/probe3002.dll" /implib:"$work/leaf.lib"
    "${compile[@]}" -DBRIDGE
    "${link[@]}" /dll /noentry /base:0x13000000 /out:"$out/control/bridge.dll" /implib:"$work/bridge.lib" "$work/leaf.lib"
    "${compile[@]}"
    "${link[@]}" /entry:mainCRTStartup /subsystem:console /out:"$out/control/direct.exe" "$work/kernel32.lib" "$work/leaf.lib"
    "${compile[@]}" -DCHAIN
    "${link[@]}" /entry:mainCRTStartup /subsystem:console /out:"$out/control/chain.exe" "$work/kernel32.lib" "$work/bridge.lib"
    local dll name libs=()
    for dll in authz:AuthzFreeContext dbgeng:DebugCreate; do
        name=${dll%%:*}
        printf '%s\n' "LIBRARY $name.dll" EXPORTS "${dll#*:}" >"$work/$name.def"
        llvm-dlltool -m "$arch" -d "$work/$name.def" -l "$work/$name.lib"
        libs+=("$work/$name.lib")
    done
    "${compile[@]}" -Wno-deprecated-non-prototype -Wno-strict-prototypes -DSYSTEM
    "${link[@]}" /entry:mainCRTStartup /subsystem:console /safeseh:no /out:"$out/control/system.exe" "$work/kernel32.lib" "${libs[@]}"
    cp "$out/control/system.exe" "$out/missing/"
    cp "$out/control/"{direct.exe,chain.exe,bridge.dll} "$out/missing/"
}
build x86 i686 i386 "$1/32"
build x64 x86_64 i386:x86-64 "$1/64"
