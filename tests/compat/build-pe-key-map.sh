#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-key-map.sh OUT64 OUT32
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() { # machine dll name@bytes...
    local machine=$1 dll=$2 name
    shift 2
    { echo "LIBRARY $dll.dll"; echo EXPORTS; for name in "$@"; do [ "$machine" = i386 ] && echo "$name" || echo "${name%@*}"; done; } >"$work/$dll.def"
    llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build() { # target machine linker-machine entry out
    library "$2" kernel32 ExitProcess@4 GetLastError@0 SetLastError@4 Sleep@4 GetCommandLineW@0
    library "$2" user32 MapVirtualKeyW@8 MapVirtualKeyA@8 MapVirtualKeyExW@12 MapVirtualKeyExA@12 VkKeyScanExW@8 ToUnicodeEx@28 \
        GetKeyboardLayout@4 GetKeyNameTextW@12 RegisterClassW@4 CreateWindowExW@48 DefWindowProcW@16 GetMessageW@16 DispatchMessageW@4
    clang --target="$1" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_key_map.c" -o "$work/test.obj"
    lld-link /machine:"$3" /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no /out:"$4" "$work/test.obj" \
        "$work/kernel32.lib" "$work/user32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 "$1"
build i686-pc-windows-msvc i386 x86 "$2"
