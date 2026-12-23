#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-dwrite-text.sh OUTPUT [32]: the 32-bit program uses __stdcall for
# every function, as COM methods do.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
exports=(ExitProcess@4 LoadLibraryA@4 GetProcAddress@8 GetProcessHeap@0 HeapAlloc@12 HeapFree@12
         CreateFileW@28 WriteFile@20 CloseHandle@4 DeleteFileW@4)
if [[ ${2:-} == 32 ]]; then
    arch=i386 target=i686 machine=x86 flags=(-mrtd)
else
    arch=i386:x86-64 target=x86_64 machine=x64 flags=() exports=("${exports[@]%@*}")
fi
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${exports[@]}" >"$work/kernel32.def"
llvm-dlltool -k -m "$arch" -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=$target-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin -mno-stack-arg-probe \
    -Wall -Wextra -Werror "${flags[@]}" -c "$(dirname "$0")/windows_dwrite_text.c" -o "$work/test.obj"
lld-link /machine:$machine /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no \
    /out:"$1" "$work/test.obj" "$work/kernel32.lib"
