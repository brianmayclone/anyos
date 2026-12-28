#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-package-manager.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
here=$(dirname "$0")
build() { # machine of dlltool, target, machine of the linker, output, decorated names
    printf '%s\n' "LIBRARY kernel32.dll" EXPORTS "ExitProcess${5:+@4}" >"$work/kernel32.def"
    printf '%s\n' "LIBRARY combase.dll" EXPORTS "RoInitialize${5:+@4}" "RoActivateInstance${5:+@8}" \
        "WindowsCreateString${5:+@12}" "WindowsDeleteString${5:+@4}" >"$work/combase.def"
    for dll in kernel32 combase; do
        llvm-dlltool -k -m "$1" -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$2" -Os -ffreestanding -fno-builtin -fno-stack-protector \
        -Wall -Wextra -Werror -c "$here/windows_package_manager.c" -o "$work/test.obj"
    lld-link "/machine:$3" /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /safeseh:no \
        "/out:$4" "$work/test.obj" "$work/kernel32.lib" "$work/combase.lib"
}
build i386 i686-pc-windows-msvc x86 "$1" stdcall
build i386:x86-64 x86_64-pc-windows-msvc x64 "$2" ""
