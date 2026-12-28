#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-ucrt-names.sh OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess GetWindowsDirectoryA >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY ucrtbase.dll' EXPORTS _errno _findfirst64 _findnext64 _findclose _strtoi64_l _strtoui64_l _towlower_l \
    _iswspace_l _iswlower_l _iswcntrl_l iswlower _strcoll_l mblen _putenv getenv _ui64toa mbsrtowcs logb _create_locale _free_locale _get_current_locale >"$tmp/ucrt.def"
for name in kernel32 ucrt; do llvm-dlltool -m i386:x86-64 -d "$tmp/$name.def" -l "$tmp/$name.lib"; done
clang --target=x86_64-w64-windows-gnu -Os -ffreestanding -fno-builtin -fshort-wchar -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_ucrt_names.c" -o "$tmp/test.obj"
lld-link /nodefaultlib /subsystem:console /entry:start /out:"$1" "$tmp/test.obj" "$tmp/kernel32.lib" "$tmp/ucrt.lib"
