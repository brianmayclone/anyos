#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-keyboard-dll.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    library() {
        local dll=$1 names=("${@:2}")
        if [[ $machine == x64 ]]; then names=("${names[@]%@*}"); fi
        printf '%s\n' "LIBRARY $dll" EXPORTS "${names[@]}" >"$tmp/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    }
    library kernel32.dll ExitProcess@4 GetSystemDirectoryA@8 LoadLibraryA@4 GetProcAddress@8
    library user32.dll GetKeyboardLayoutNameA@4 VkKeyScanW@4
    library advapi32.dll RegOpenKeyExA@20 RegQueryValueExA@24
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_keyboard_dll.c" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /safeseh:no /out:"$out" \
        "$tmp/test.obj" "$tmp/kernel32.dll.lib" "$tmp/user32.dll.lib" "$tmp/advapi32.dll.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
