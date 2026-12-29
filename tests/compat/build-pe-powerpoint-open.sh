#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess OutputDebugStringA >"$work/kernel32.def"
printf '%s\n' 'LIBRARY ole32.dll' EXPORTS CoInitializeEx CoUninitialize CLSIDFromProgID CoCreateInstance >"$work/ole32.def"
printf '%s\n' 'LIBRARY oleaut32.dll' EXPORTS VariantClear SysAllocString SysFreeString >"$work/oleaut32.def"
for dll in kernel32 ole32 oleaut32; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_powerpoint_open.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$out" "$work/client.obj" "$work"/*.lib
