#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output directory}
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
def() {
    dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
for arch in x86 x64; do
    if [ "$arch" = x86 ]; then
        target=i686; machine=i386; name=idle
        def kernel32 ExitProcess@4 GetCommandLineW@0 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 CloseHandle@4 Sleep@4
        def user32 WaitForInputIdle@8 GetMessageW@16 SetTimer@16 KillTimer@8 MsgWaitForMultipleObjectsEx@20
    else
        target=x86_64; machine=i386:x86-64; name=idle64
        def kernel32 ExitProcess GetCommandLineW CreateProcessW WaitForSingleObject GetExitCodeProcess CloseHandle Sleep
        def user32 WaitForInputIdle GetMessageW SetTimer KillTimer MsgWaitForMultipleObjectsEx
    fi
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_input_idle.c" -o "$work/idle.obj"
    lld-link /machine:"$arch" /nodefaultlib /entry:mainCRTStartup /subsystem:windows \
        /out:"$out/$name.exe" "$work/idle.obj" "$work"/*.lib
done
