#!/bin/sh
# SPDX-License-Identifier: MIT
# build-pe-socket-events.sh OUT32 OUT64
set -eu
source=$(dirname "$0")/windows_socket_events.c
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 WaitForSingleObject@8 >"$work/kernel32.32"
printf '%s\n' 'LIBRARY ws2_32.dll' EXPORTS WSAStartup@8 WSAGetLastError@0 WSACreateEvent@0 WSACloseEvent@4 WSAEventSelect@12 \
    WSAEnumNetworkEvents@12 WSASocketW@24 bind@12 listen@8 getsockname@12 connect@12 closesocket@4 >"$work/ws2_32.32"
for dll in kernel32 ws2_32; do
    sed 's/@.*//' "$work/$dll.32" >"$work/$dll.64"
    llvm-dlltool -k -m i386 -d "$work/$dll.32" -l "$work/$dll.32.lib"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.64" -l "$work/$dll.64.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror -c "$source" -o "$work/32.obj"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror -c "$source" -o "$work/64.obj"
lld-link /machine:x86 /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/32.obj" "$work/"*.32.lib
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$2" "$work/64.obj" "$work/"*.64.lib
