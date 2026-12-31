#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-unload64.sh DIRECTORY (keep both EXEs and all four DLLs together)
set -euo pipefail
out=${1:?expected an output directory}
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess LoadLibraryA FreeLibrary \
    GetModuleHandleA GetModuleHandleExA GetProcAddress >"$work/k.def"
llvm-dlltool -m i386:x86-64 -d "$work/k.def" -l "$work/k.lib"
flags=(--target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin -Wall -Wextra -Werror)
src="$(dirname "$0")/windows_unload64.c"
clang "${flags[@]}" -DLIBRARY -c "$src" -o "$work/lib.obj"
clang "${flags[@]}" -c "$src" -o "$work/exe.obj"
for dll in static64 drop64; do
    base=0x180000000
    if [[ $dll == static64 ]]; then base=0x181000000; fi
    lld-link /machine:x64 /nodefaultlib /dll /entry:DllMain /fixed /dynamicbase:no /base:$base \
        /out:"$out/$dll.dll" /implib:"$work/$dll.lib" "$work/lib.obj"
done
cp "$out/drop64.dll" "$out/again64.dll"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out/unload64.exe" "$work/exe.obj" "$work/static64.lib" "$work/k.lib"

clang "${flags[@]}" -DIMPORTER -c "$src" -o "$work/importer.obj"
lld-link /machine:x64 /nodefaultlib /dll /noentry /base:0x182000000 \
    /out:"$out/uses64.dll" /implib:"$work/uses64.lib" "$work/importer.obj" "$work/drop64.lib"
clang "${flags[@]}" -DDEPENDENCY -c "$src" -o "$work/dep.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out/dep64.exe" "$work/dep.obj" "$work/static64.lib" "$work/k.lib"
