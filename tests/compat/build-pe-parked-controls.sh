#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-parked-controls.sh OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess GetModuleHandleW >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY USER32.dll' EXPORTS RegisterClassExW GetClassInfoExW CreateWindowExW DestroyWindow IsWindow \
    IsWindowVisible IsChild SetParent GetParent GetWindowRect SendMessageW CallWindowProcW DefWindowProcW >"$tmp/user.def"
for dll in kernel user; do
    llvm-dlltool -m i386:x86-64 -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_parked_controls.c" -o "$tmp/test.obj"
lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$tmp/test.obj" "$tmp/kernel.lib" "$tmp/user.lib"
