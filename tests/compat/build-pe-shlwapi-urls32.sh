#!/bin/sh
# SPDX-License-Identifier: MIT
# Run the same URL vectors on the host first, then build the PE32 guest probe.
set -eu
out=$1
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
sourcefile=$(dirname "$0")/windows_shlwapi_urls32.c
clang -DHOST_TEST -fshort-wchar -Wall -Wextra -Werror "$sourcefile" -o "$work/check"
"$work/check"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY shlwapi.dll' EXPORTS PathIsURLW@4 UrlIsW@8 UrlGetLocationW@4 UrlUnescapeW@16 \
    PathCreateFromUrlW@16 UrlCreateFromPathW@16 >"$work/shlwapi.def"
for dll in kernel32 shlwapi; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$sourcefile" -o "$work/probe.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out/urls32.exe" \
    "$work/probe.obj" "$work/kernel32.lib" "$work/shlwapi.lib"
