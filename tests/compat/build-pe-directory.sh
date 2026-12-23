#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Inject the entire output directory as C:/game and run wxe run C:/game/directory.exe.
set -euo pipefail
out=${1:?output directory}
here=$(dirname "$0")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$out/bin64"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetProcAddress GetModuleHandleA LoadLibraryA ExitProcess >"$tmp/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
compile=(clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -c)
"${compile[@]}" "$here/windows_dependency.c" -o "$tmp/sibling.obj"
lld-link /dll /nodefaultlib /entry:attach /base:0x292000000 /out:"$out/bin64/sibling.dll" \
    /implib:"$tmp/sibling.lib" "$tmp/sibling.obj"
"${compile[@]}" -DPROVIDER "$here/windows_dll_directory.c" -o "$tmp/provider.obj"
lld-link /dll /nodefaultlib /entry:attach /base:0x293000000 /out:"$out/bin64/provider.dll" \
    /implib:"$tmp/provider.lib" "$tmp/provider.obj" "$tmp/sibling.lib"
mkdir -p "$out/extra"
base=0x294000000
for copy in extra/extra beside unsigned; do
    lld-link /dll /nodefaultlib /entry:attach /base:$base /out:"$out/$copy.dll" /implib:"$tmp/copy.lib" "$tmp/sibling.obj"
    base=$((base + 0x1000000))
done
"${compile[@]}" "$here/windows_dll_directory.c" -o "$tmp/client.obj"
lld-link /entry:mainCRTStartup /subsystem:console /nodefaultlib /out:"$out/directory.exe" \
    "$tmp/client.obj" "$tmp/kernel32.lib"
