#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-user-legacy.sh DIR
set -euo pipefail
out=$1
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
compile=(clang -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror
         -c "$(dirname "$0")/windows_user_legacy.c" -o "$work/test.obj")
for bits in 32 64; do
    target=i686; machine=x86
    if [[ $bits == 64 ]]; then target=x86_64; machine=x64; fi
    "${compile[@]}" --target="$target-pc-windows-msvc" -DTEST_DLL
    lld-link /machine:"$machine" /dll /nodefaultlib /entry:DllMain /timestamp:0 \
        /out:"$out/wxetest$bits.dll" /implib:"$work/test.lib" "$work/test.obj"
done
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 >"$work/k.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS RegOpenKeyExW@20 RegQueryValueExW@24 \
    RegCloseKey@4 RegCreateKeyExW@36 RegSetValueExW@24 >"$work/a.def"
for dll in k a; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
for name in alt verify; do
    "${compile[@]}" --target=i686-pc-windows-msvc "-D${name^^}"
    lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
        /out:"$out/$name.exe" "$work/test.obj" "$work/k.lib" "$work/a.lib"
done
