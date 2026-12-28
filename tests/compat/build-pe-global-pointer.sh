#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-global-pointer.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetProcessHeap@0 HeapAlloc@12 GlobalAlloc@8 GlobalLock@4 GlobalUnlock@4 GlobalSize@4 GlobalFlags@4 GlobalFree@4 GetLastError@0 SetLastError@4 >"$tmp/kernel32.def"
for target in i686 x86_64; do
    arch=i386 output=$1 flags=(/safeseh:no)
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2 flags=()
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for def in "$tmp"/*.def; do llvm-dlltool -m "$arch" -k -d "$def" -l "${def%.def}.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_global_pointer.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:start /subsystem:console "${flags[@]}" /out:"$output" "$tmp/test.obj" "$tmp"/*.lib
done
