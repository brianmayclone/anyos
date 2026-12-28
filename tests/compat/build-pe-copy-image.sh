#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-copy-image.sh OUT64 OUT32
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() { # target name exports...
    local machine=$1 name=$2; shift 2
    { echo "LIBRARY $name.dll"; echo EXPORTS
      for f in "$@"; do [ "$machine" = i386 ] && echo "$f" || echo "${f%@*}"; done; } >"$work/$name.def"
    llvm-dlltool -m "$machine" -k -d "$work/$name.def" -l "$work/$name.lib"
}
build() { # target machine linker-machine out
    library "$2" user32 CopyImage@20 CreateIconIndirect@4 GetIconInfo@8 DestroyIcon@4 DestroyCursor@4
    library "$2" gdi32 CreateBitmap@20 DeleteObject@4 GetBitmapBits@12
    library "$2" kernel32 GetLastError@0 SetLastError@4 ExitProcess@4
    clang --target="$1" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_copy_image.c" -o "$work/test.obj"
    lld-link /machine:"$3" /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no /out:"$4" \
        "$work/test.obj" "$work/user32.lib" "$work/gdi32.lib" "$work/kernel32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 "$1"
build i686-pc-windows-msvc i386 x86 "$2"
