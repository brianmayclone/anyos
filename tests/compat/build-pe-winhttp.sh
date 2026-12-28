#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-winhttp.sh PE32.exe PE32+.exe, needs winhttp_server.py on the host
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4 dll
    declare -A names=(
        [kernel32]="ExitProcess@4 Sleep@4 GetLastError@0 SetLastError@4 GetTickCount@0 GetCurrentThreadId@0 CreateEventW@16 SetEvent@4 WaitForSingleObject@8"
        [winhttp]="WinHttpOpen@20 WinHttpConnect@16 WinHttpOpenRequest@28 WinHttpAddRequestHeaders@16 WinHttpSetOption@16 WinHttpQueryOption@16 WinHttpSetStatusCallback@16 WinHttpSendRequest@28 WinHttpWriteData@16 WinHttpReceiveResponse@8 WinHttpQueryHeaders@24 WinHttpQueryDataAvailable@8 WinHttpReadData@16 WinHttpQueryAuthSchemes@16 WinHttpSetCredentials@24 WinHttpGetProxyForUrl@16 WinHttpCloseHandle@4 WinHttpSetTimeouts@20"
    )
    for dll in "${!names[@]}"; do
        local list=(${names[$dll]})
        [[ $machine == x64 ]] && list=("${list[@]%@*}")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_winhttp.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work"/{kernel32,winhttp}.lib
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
