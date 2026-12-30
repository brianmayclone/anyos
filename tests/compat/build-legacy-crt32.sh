#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf 'LIBRARY MSVCRT.dll\nEXPORTS\n __dllonexit\n _onexit\n _cexit\n free\n sprintf\n _vsnprintf\n __p__fmode\n __p__commode\n _fmode DATA\n _commode DATA\n __getmainargs\n __wgetmainargs\n __set_app_type\n __initenv DATA\n __winitenv DATA\n _wcmdln DATA\n' >"$tmp/crt.def"
printf 'LIBRARY KERNEL32.dll\nEXPORTS\n ExitProcess@4\n' >"$tmp/kernel.def"
for name in crt kernel; do
    llvm-dlltool -m i386 -k -d "$tmp/$name.def" -l "$tmp/$name.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_legacy_crt32.c" -o "$tmp/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"${1:-legacy-crt32.exe}" "$tmp/test.obj" "$tmp/kernel.lib" "$tmp/crt.lib"
