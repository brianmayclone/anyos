#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-url-cache.sh OUT32 OUT64
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel=(ExitProcess@4 GetLastError@0 CreateFileW@28 WriteFile@20 CloseHandle@4 GetFileAttributesW@4)
internet=(GetUrlCacheEntryInfoW@12 CreateUrlCacheEntryW@20 CommitUrlCacheEntryW@44 SetUrlCacheEntryInfoW@12
    DeleteUrlCacheEntryW@4 RetrieveUrlCacheEntryFileW@16 UnlockUrlCacheEntryFileW@8)
build() { # machine triple linker out
    local dll names
    for dll in kernel32 wininet; do
        names=("${kernel[@]}")
        [ $dll = wininet ] && names=("${internet[@]}")
        [ "$3" = x64 ] && names=("${names[@]%@*}")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${names[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$1" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$2" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_url_cache.c" -o "$work/test.obj"
    lld-link /machine:"$3" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$4" "$work"/{test.obj,kernel32.lib,wininet.lib}
}
build i386 i686-pc-windows-msvc x86 "${1:-urlcache32.exe}"
build i386:x86-64 x86_64-pc-windows-msvc x64 "${2:-urlcache64.exe}"
