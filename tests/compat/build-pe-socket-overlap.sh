#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-socket-overlap.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
library() {
    local names=("${@:2}")
    [[ $machine == x64 ]] && names=("${names[@]%@*}")
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${names[@]}" >"$tmp/$1.def"
    llvm-dlltool -k -m "$libraries" -d "$tmp/$1.def" -l "$tmp/$1.lib"
}
build() { # OUT TARGET MACHINE LIBRARIES
    local out=$1 target=$2 machine=$3 libraries=$4
    library kernel32 ExitProcess@4 GetLastError@0 WaitForSingleObject@8 CreateEventW@16 CreateIoCompletionPort@16 \
        GetQueuedCompletionStatus@20 SetFileCompletionNotificationModes@8 CancelIoEx@8
    library ws2_32 WSAStartup@8 WSAGetLastError@0 WSASocketW@24 bind@12 listen@8 getsockname@12 connect@12 accept@12 \
        ioctlsocket@12 send@16 recv@16 closesocket@4 WSASend@28 WSARecv@28 WSAGetOverlappedResult@20 WSAIoctl@36 setsockopt@20
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_socket_overlap.c" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$tmp/test.obj" "$tmp"/{kernel32,ws2_32}.lib
}
build "$1" i686 x86 i386
build "$2" x86_64 x64 i386:x86-64
