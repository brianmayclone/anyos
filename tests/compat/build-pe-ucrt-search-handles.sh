#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-ucrt-search-handles.sh OUT [api|ucrtbase|msvcrt] [64|32] [times|metadata]
set -euo pipefail
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
case ${3:-64} in
    64) cpu=x86_64; machine=i386:x86-64; link=x64
        kernel=(ExitProcess SetLastError GetLastError) ;;
    32) cpu=i686; machine=i386; link=x86
        kernel=(ExitProcess@4 SetLastError@4 GetLastError@0) ;;
    *) echo "Expected 64 or 32" >&2; exit 2 ;;
esac
flags=()
case ${4:-} in
    '') ;;
    times|metadata)
        flags=(-DSEARCH_TIMES)
        if [[ $4 == metadata ]]; then flags+=(-DEXACT_METADATA); fi
        if [[ $link == x86 ]]; then
            kernel+=(CreateFileW@28 SetFileTime@16 CloseHandle@4 FindFirstFileW@8 FindClose@4)
        else
            kernel+=(CreateFileW SetFileTime CloseHandle FindFirstFileW FindClose)
        fi ;;
    *) exit 2 ;;
esac
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${kernel[@]}" >"$work/k.def"
search=(_wfindfirst64 _wfindnext64 _findfirst64 _findnext64
        _wfindfirst64i32 _wfindnext64i32 _findfirst64i32 _findnext64i32 _findclose)
case ${2:-api} in
    api)
        printf '%s\n' 'LIBRARY api-ms-win-crt-filesystem-l1-1-0.dll' EXPORTS "${search[@]}" >"$work/f.def"
        printf '%s\n' 'LIBRARY api-ms-win-crt-runtime-l1-1-0.dll' EXPORTS _errno >"$work/r.def"
        ;;
    ucrtbase|msvcrt)
        printf '%s\n' "LIBRARY $2.dll" EXPORTS "${search[@]}" _errno >"$work/f.def"
        ;;
    *) echo "Expected api, ucrtbase or msvcrt" >&2; exit 2 ;;
esac
for def in "$work/"*.def; do
    llvm-dlltool -m "$machine" -k -d "$def" -l "${def%.def}.lib"
done
clang --target="$cpu-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror "${flags[@]}" -c "$(dirname "$0")/windows_ucrt_search_handles.c" -o "$work/client.obj"
lld-link /machine:"$link" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/"*.lib
