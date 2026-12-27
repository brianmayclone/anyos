#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-shell-text.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY SHLWAPI.dll' EXPORTS StrChrA@8 StrChrIA@8 StrChrIW@8 StrRChrA@12 StrStrA@8 StrSpnA@8 StrCSpnW@8 StrCmpNA@12 StrCmpNIA@12 StrCmpNIW@12 StrTrimA@8 StrCmpLogicalW@8 StrFormatByteSizeW@16 StrFormatByteSizeA@12 StrFormatByteSizeEx@20 StrFormatKBSizeW@16 PathCompactPathW@12 PathSkipRootW@4 >"$tmp/shlwapi.def"
for target in i686 x86_64; do
    arch=i386 output=$1 flags=(/safeseh:no)
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2 flags=()
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
        printf '%s\n' 'LIBRARY api-ms-win-core-path-l1-1-0.dll' EXPORTS PathCchRemoveExtension >"$tmp/api-ms-win-core-path-l1-1-0.def"
        printf '%s\n' 'LIBRARY ntdll.dll' EXPORTS RtlGetNtVersionNumbers >"$tmp/ntdll.def"
    fi
    for def in "$tmp"/*.def; do llvm-dlltool -m "$arch" -k -d "$def" -l "${def%.def}.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_shell_text.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:start /subsystem:console "${flags[@]}" /out:"$output" "$tmp/test.obj" "$tmp"/*.lib
done
