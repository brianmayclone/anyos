#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-internet.sh PE32.exe PE32+.exe [--decoding-only], needs winhttp_server.py on the host
set -euo pipefail
flags=()
case ${3-} in
    --decoding-only) flags+=(-DDECODING_ONLY=1) ;;
    "") ;;
    *) exit 2 ;;
esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4 dll
    declare -A names=(
        [kernel32]="ExitProcess@4 Sleep@4 GetLastError@0 GetTickCount@0 GetCurrentThreadId@0 CreateEventW@16 SetEvent@4 WaitForSingleObject@8"
        [wininet]="InternetOpenA@20 InternetOpenW@20 InternetConnectA@32 InternetConnectW@32 InternetOpenUrlW@24 HttpOpenRequestA@32 HttpOpenRequestW@32 HttpAddRequestHeadersW@16 HttpSendRequestA@20 HttpSendRequestW@20 HttpSendRequestExW@20 HttpEndRequestW@16 HttpQueryInfoA@20 HttpQueryInfoW@20 InternetWriteFile@16 InternetReadFile@16 InternetQueryDataAvailable@16 InternetQueryOptionW@16 InternetSetOptionW@16 InternetSetStatusCallbackW@8 InternetGetCookieExW@24 InternetSetCookieExW@20 InternetCanonicalizeUrlW@16 FtpDeleteFileW@8 InternetCloseHandle@4"
    )
    for dll in "${!names[@]}"; do
        local list=(${names[$dll]})
        [[ $machine == x64 ]] && list=("${list[@]%@*}")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        "${flags[@]}" -Wall -Wextra -Werror -c "$(dirname "$0")/windows_internet.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work"/{kernel32,wininet}.lib
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
