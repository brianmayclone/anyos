#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the restart settings probe for PE32 and PE32+ without a Windows SDK.
set -euo pipefail
out32=${1:?PE32 output executable}
out64=${2:?PE32+ output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build_restart() {
    local out=$1 target=$2 machine=$3 arch=$4
    local names=(ExitProcess@4 RegisterApplicationRestart@8 UnregisterApplicationRestart@0
                 GetApplicationRestartSettings@16 OpenProcess@12 GetCurrentProcessId@0 CloseHandle@4 LoadLibraryW@4 GetProcAddress@8)
    if [[ $machine == x64 ]]; then names=("${names[@]%@*}"); fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${names[@]}" >"$work/kernel32.def"
    llvm-dlltool -m "$arch" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$target-pc-windows-msvc" -O2 -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_restart.c" -o "$work/restart.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out" "$work/restart.obj" "$work/kernel32.lib"
}
build_restart "$out32" i686 x86 i386
build_restart "$out64" x86_64 x64 i386:x86-64
