#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-ucrt-search-handles.sh OUT64
set -euo pipefail
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess SetLastError GetLastError >"$work/k.def"
printf '%s\n' 'LIBRARY api-ms-win-crt-filesystem-l1-1-0.dll' EXPORTS _wfindfirst64 _wfindnext64 _findfirst64 _findnext64 _wfindfirst64i32 _wfindnext64i32 _findfirst64i32 _findnext64i32 _findclose >"$work/f.def"
printf '%s\n' 'LIBRARY api-ms-win-crt-runtime-l1-1-0.dll' EXPORTS _errno >"$work/r.def"
for dll in k f r; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_ucrt_search_handles.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/"*.lib
