#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-check-enter.sh OUT64 OUT32. Press Space, then Enter. Expect exit 0.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
kernel=(GetModuleHandleW@4 ExitProcess@4)
user=(DialogBoxIndirectParamW@20 EndDialog@8 GetDlgItem@8 SetFocus@4 IsDlgButtonChecked@8 SetTimer@16)
build() { # TARGET MACHINE UNDECORATE OUT
    printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS "${kernel[@]}" | sed "$3" >"$tmp/kernel.def"
    printf '%s\n' 'LIBRARY USER32.dll' EXPORTS "${user[@]}" | sed "$3" >"$tmp/user.def"
    for dll in kernel user; do llvm-dlltool -m "$2" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$1-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_check_enter.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$4" "$tmp/test.obj" "$tmp/kernel.lib" "$tmp/user.lib"
}
build x86_64 i386:x86-64 's/@[0-9]*$//' "$1"
build i686 i386 '' "$2"
