#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 CreateEventW@16 WaitForSingleObject@8 CloseHandle@4 CreateIoCompletionPort@16 GetQueuedCompletionStatus@20 SetFileCompletionNotificationModes@8 SetHandleInformation@12 GetHandleInformation@8 >"$work/kernel32.def"
cat >"$work/ws.def" <<'DEF'
LIBRARY WS2_32.dll
EXPORTS
 WSAStartup@8 @115 NONAME
 WSACleanup@0 @116 NONAME
 WSAGetLastError@0
 getaddrinfo@16
 freeaddrinfo@4
 socket@12 @23 NONAME
 inet_addr@4 @11 NONAME
 WSASocketA@24
 WSASocketW@24
 WSAEnumProtocolsA@12
 WSAEnumProtocolsW@12
 bind@12 @2 NONAME
 closesocket@4 @3 NONAME
 connect@12 @4 NONAME
 listen@8 @13 NONAME
 accept@12 @1 NONAME
 getsockname@12
 getsockopt@20 @7 NONAME
 setsockopt@20 @21 NONAME
 send@16
 recv@16
 sendto@24
 recvfrom@24
 select@20 @18 NONAME
 __WSAFDIsSet@8 @151 NONAME
 ioctlsocket@12 @10 NONAME
 WSAIoctl@36
 WSACreateEvent@0
 WSACloseEvent@4
 WSAEventSelect@12
 WSAEnumNetworkEvents@12
 WSAWaitForMultipleEvents@20
DEF
machine=i386
target=i686
link=x86
extra=()
if [[ ${2:-} == x64 || ${2:-} == x64-legacy ]]; then
    machine=i386:x86-64
    target=x86_64
    link=x64
    printf '%s\n' 'LIBRARY MSWSOCK.dll' EXPORTS AcceptEx GetAcceptExSockaddrs >"$work/mswsock.def"
    llvm-dlltool -m "$machine" -d "$work/mswsock.def" -l "$work/mswsock.lib"
    printf '%s\n' 'LIBRARY IPHLPAPI.dll' EXPORTS GetAdaptersAddresses >"$work/iphelper.def"
    llvm-dlltool -m "$machine" -d "$work/iphelper.def" -l "$work/iphelper.lib"
    extra+=("$work/mswsock.lib" "$work/iphelper.lib")
    sed -i -E 's/([[:alnum:]_])@[0-9]+/\1/g' "$work"/*.def
fi
if [[ ${2:-} == x64-legacy ]]; then
    # Open via WS2_32, use legacy sockets and clean up via WSOCK32.
    # Split the v2-only APIs out of the original import library.
    v2='^ (WSAStartup|WSASocketA|WSASocketW|WSAEnumProtocolsA|WSAEnumProtocolsW|WSAIoctl|WSACreateEvent|WSACloseEvent|WSAEventSelect|WSAEnumNetworkEvents|WSAWaitForMultipleEvents|getaddrinfo|freeaddrinfo)( |$)'
    { head -2 "$work/ws.def"; grep -E "$v2" "$work/ws.def"; } >"$work/v2.def"
    grep -Ev "$v2" "$work/ws.def" | sed 's/WS2_32.dll/WSOCK32.dll/; s/ @[0-9]* NONAME//' >"$work/legacy.def"
    mv "$work/legacy.def" "$work/ws.def"
    llvm-dlltool -m "$machine" -d "$work/v2.def" -l "$work/v2.lib"
    extra+=("$work/v2.lib")
fi
for dll in kernel32 ws; do
    llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_winsock32.c" -o "$work/net.obj"
lld-link /machine:"$link" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/net.obj" "$work/kernel32.lib" "$work/ws.lib" "${extra[@]}"
