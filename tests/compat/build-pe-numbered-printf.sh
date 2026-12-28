#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-numbered-printf.sh OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY ucrtbase.dll' EXPORTS _errno __stdio_common_vsprintf_p __stdio_common_vswprintf_p llround remainder log2l rintf >"$tmp/ucrt.def"
for name in kernel32 ucrt; do llvm-dlltool -m i386:x86-64 -d "$tmp/$name.def" -l "$tmp/$name.lib"; done
clang --target=x86_64-w64-windows-gnu -Os -ffreestanding -fno-builtin -fshort-wchar -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_numbered_printf.c" -o "$tmp/test.obj"
lld-link /nodefaultlib /subsystem:console /entry:start /out:"$1" "$tmp/test.obj" "$tmp/kernel32.lib" "$tmp/ucrt.lib"
