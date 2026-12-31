#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-url-decode.sh PE32.exe PE32+.exe, needs winhttp_server.py on the host
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
declare -A names=(
    [kernel32]="ExitProcess@4 GetLastError@0"
    [wininet]="InternetCrackUrlW@16 InternetCrackUrlA@16 InternetOpenW@20 InternetConnectW@32 HttpOpenRequestW@32 HttpAddRequestHeadersW@16 HttpSendRequestW@20 InternetReadFile@16"
    [winhttp]="WinHttpCrackUrl@16"
)
build() {
    local machine=$1 target=$2 arch=$3 out=$4 dll
    for dll in "${!names[@]}"; do
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS ${names[$dll]} >"$work/$dll.def"
        # Only 32-bit names carry the size of the arguments.
        [[ $machine == x86 ]] || sed -i 's/@[0-9]*$//' "$work/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fshort-wchar -fno-builtin -fno-stack-protector \
        -mno-stack-arg-probe -Wall -Wextra -Werror -c "$(dirname "$0")/windows_url_decode.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work"/{kernel32,wininet,winhttp}.lib
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
