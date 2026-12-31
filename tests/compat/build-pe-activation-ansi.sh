#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-activation-ansi.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s' '<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"/>' >"$tmp/a.manifest"
printf '%s\n' 'Narrow 24 "a.manifest"' '7 24 "a.manifest"' >"$tmp/a.rc"
(cd "$tmp" && llvm-rc /fo a.res a.rc)
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS CreateActCtxA@4 ReleaseActCtx@4 ActivateActCtx@8 DeactivateActCtx@8 \
    GetModuleHandleW@4 GetLastError@0 SetLastError@4 ExitProcess@4 >"$tmp/kernel.def"
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp/kernel.def"
    fi
    llvm-dlltool -m "$arch" -k -d "$tmp/kernel.def" -l "$tmp/kernel.lib"
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_activation_ansi.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /manifest:no /out:"$output" "$tmp/test.obj" "$tmp/a.res" "$tmp/kernel.lib"
done
