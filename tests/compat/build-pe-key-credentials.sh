#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-key-credentials.sh OUT64. MINGW_INCLUDE is the folder of windows.h.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY combase.dll' EXPORTS RoInitialize RoGetActivationFactory RoActivateInstance WindowsCreateString >"$tmp/combase.def"
for name in kernel32 combase; do llvm-dlltool -m i386:x86-64 -d "$tmp/$name.def" -l "$tmp/$name.lib"; done
clang --target=x86_64-w64-windows-gnu -std=gnu11 -isystem "${MINGW_INCLUDE:-/usr/share/mingw-w64/include}" -Os -ffreestanding -fno-builtin \
    -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror -c "$(dirname "$0")/windows_key_credentials.c" -o "$tmp/test.obj"
lld-link /nodefaultlib /subsystem:console /entry:start /out:"$1" "$tmp/test.obj" "$tmp/kernel32.lib" "$tmp/combase.lib"
