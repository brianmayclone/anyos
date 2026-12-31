#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-display-driver.sh OUT64 OUT32
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
calls='OpenAdapterFromLuid CloseAdapter EnumAdapters EnumAdapters2 EnumAdapters3 QueryAdapterInfo CreateDevice Escape'
build() { # machine of dlltool, of clang, of the linker, suffix of each name, entry, output
    { printf 'LIBRARY gdi32.dll\nEXPORTS\n'; printf "D3DKMT%s$4\n" $calls; } >"$work/gdi32.def"
    printf 'LIBRARY kernel32.dll\nEXPORTS\nExitProcess%s\n' "$4" >"$work/kernel32.def"
    if [ -n "$4" ]; then create=@36 set=@24; else create='' set=''; fi
    printf 'LIBRARY advapi32.dll\nEXPORTS\nRegCreateKeyExW%s\nRegSetValueExW%s\n' "$create" "$set" >"$work/advapi32.def"
    for module in gdi32 kernel32 advapi32; do
        llvm-dlltool -m "$1" -k -d "$work/$module.def" -l "$work/$module.lib"
    done
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_display_driver.c" -o "$work/probe.obj"
    lld-link "/machine:$3" /nodefaultlib /entry:mainCRTStartup /subsystem:console "/out:$5" \
        "$work/probe.obj" "$work/gdi32.lib" "$work/kernel32.lib" "$work/advapi32.lib"
}
build i386:x86-64 x86_64 x64 '' "$1"
build i386 i686 x86 @4 "$2"
