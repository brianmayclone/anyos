#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-property-keys.sh OUT32 OUT64, exit 0
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY ole32.dll' EXPORTS CoTaskMemFree@4 >"$tmp/ole.def"
printf '%s\n' 'LIBRARY propsys.dll' EXPORTS PSGetPropertyKeyFromName@8 PSGetNameFromPropertyKey@8 \
    PSGetPropertyDescription@12 PSGetPropertyDescriptionByName@12 >"$tmp/prop.def"
for target in i686 x86_64; do
    arch=i386 output=$1
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2
        sed -i -E 's/@[0-9]+$//' "$tmp"/*.def
    fi
    for dll in kernel ole prop; do llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"; done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_property_keys.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" "$tmp"/{test.obj,kernel.lib,ole.lib,prop.lib}
done
