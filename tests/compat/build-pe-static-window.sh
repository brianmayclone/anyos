#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-static-window.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 Sleep@4 CreateThread@24 WaitForSingleObject@8 \
    GetExitCodeThread@8 >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY USER32.dll' EXPORTS CreateWindowExA@48 GetMessageA@16 PostMessageA@16 IsWindow@4 \
DispatchMessageA@4 DefWindowProcA@16 PostQuitMessage@4 \
    ToUnicode@24 GetClassNameA@12 SendMessageA@16 MapVirtualKeyA@8 >"$tmp/user.def"
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    if [[ $target == i686 ]]; then
        printf '%s\n' SetWindowLongA@12 GetWindowLongA@8 >>"$tmp/user.def"
    else
        sed -i -E '/WindowLongA$/d' "$tmp/user.def"
        printf '%s\n' SetWindowLongPtrA GetWindowLongPtrA >>"$tmp/user.def"
    fi
    for dll in kernel user; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_static_window.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" "$tmp/test.obj" "$tmp/kernel.lib" "$tmp/user.lib"
done
