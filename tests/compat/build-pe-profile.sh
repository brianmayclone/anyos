#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build_profile() {
    local out=$1 target=$2 machine=$3 arch=$4
    local names=(GetTempFileNameW@16 CreateFileW@28 WriteFile@20 CloseHandle@4 DeleteFileW@4
                 ExitProcess@4 ReadFile@20 WritePrivateProfileStringW@16 GetPrivateProfileIntA@16 GetPrivateProfileIntW@16)
    if [[ $machine == x64 ]]; then names=("${names[@]%@*}"); fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${names[@]}" >"$work/kernel32.def"
    llvm-dlltool -m "$arch" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_profile.c" -o "$work/profile.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
        "$work/profile.obj" "$work/kernel32.lib"
}
build_profile "$1" i686 x86 i386
if [[ -n ${2:-} ]]; then
    build_profile "$2" x86_64 x64 i386:x86-64
fi
