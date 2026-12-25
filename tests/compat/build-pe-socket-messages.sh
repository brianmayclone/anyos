#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-socket-messages.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
exports() { # DLL NAME@BYTES...
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -k -m i386 -d "$work/$1.def" -l "$work/$1.32.lib"
    sed -i 's/@.*//' "$work/$1.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$1.def" -l "$work/$1.64.lib"
}
exports ws2_32 WSAStartup@8 WSAGetLastError@0 socket@12 bind@12 listen@8 getsockname@12 connect@12 accept@12 send@16 \
    recv@16 closesocket@4 WSAAsyncSelect@16 WSAAsyncGetHostByName@20 WSAAsyncGetServByName@24 WSACancelAsyncRequest@4
exports user32 CreateWindowExA@48 PeekMessageA@20
exports kernel32 Sleep@4 ExitProcess@4
build() { # OUT WIDTH TRIPLE MACHINE [LINKER OPTION]
    clang --target="$3-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_socket_messages.c" -o "$work/test$2.obj"
    lld-link "/machine:$4" /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 "${@:5}" \
        /out:"$1" "$work/test$2.obj" "$work"/{ws2_32,user32,kernel32}."$2".lib
}
build "$1" 32 i686 x86 /safeseh:no
build "$2" 64 x86_64 x64
