#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-legacy-files.sh PE32+.exe [PE32.exe]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names=(OpenFile _lopen _lcreat _lread _lwrite _hread _hwrite _llseek _lclose
    GetVolumeInformationA IsBadCodePtr GetLastError WinExec GetFileAttributesA ExitProcess)
stack=(12 8 8 12 12 12 12 12 4 32 4 0 8 4 4)
source="$(dirname "$0")/windows_legacy_files.c"
flags=(-Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror)
{ printf '%s\n' "LIBRARY kernel32.dll" EXPORTS "${names[@]}"; } >"$work/kernel64.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel64.def" -l "$work/kernel64.lib"
clang --target=x86_64-pc-windows-msvc "${flags[@]}" -c "$source" -o "$work/test64.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test64.obj" "$work/kernel64.lib"
[[ $# -ge 2 ]] || exit 0
{
    printf '%s\n' "LIBRARY kernel32.dll" EXPORTS
    for i in "${!names[@]}"; do echo "${names[i]}@${stack[i]}"; done
} >"$work/kernel32.def"
llvm-dlltool -k -m i386 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc "${flags[@]}" -c "$source" -o "$work/test32.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /safeseh:no \
    /out:"$2" "$work/test32.obj" "$work/kernel32.lib"
