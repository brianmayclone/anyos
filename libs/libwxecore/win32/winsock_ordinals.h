// SPDX-License-Identifier: MIT
// Names behind the numbers of WS2_32 and WSOCK32, for lookups at run time. The
// loader has the same table for imports. WinSock 1.1 numbers three differently.
#pragma once

static const char *socket_export(u32 ordinal, int old) {
    static const char *const first[] = {
        0, "accept", "bind", "closesocket", "connect", "getpeername", "getsockname", "getsockopt",
        "htonl", "htons", "ioctlsocket", "inet_addr", "inet_ntoa", "listen", "ntohl", "ntohs",
        "recv", "recvfrom", "select", "send", "sendto", "setsockopt", "shutdown", "socket"};
    if (old && ordinal >= 10 && ordinal <= 12)
        return ordinal == 10 ? "inet_addr" : ordinal == 11 ? "inet_ntoa" : "ioctlsocket";
    if (ordinal < sizeof first / sizeof *first) return first[ordinal];
    static const char *const messages[] = { // from 101
        "WSAAsyncSelect", "WSAAsyncGetHostByAddr", "WSAAsyncGetHostByName", "WSAAsyncGetProtoByNumber",
        "WSAAsyncGetProtoByName", "WSAAsyncGetServByPort", "WSAAsyncGetServByName", "WSACancelAsyncRequest",
        "WSASetBlockingHook", "WSAUnhookBlockingHook", "WSAGetLastError", "WSASetLastError",
        "WSACancelBlockingCall", "WSAIsBlocking", "WSAStartup", "WSACleanup"};
    if (ordinal - 101 < sizeof messages / sizeof *messages) return messages[ordinal - 101];
    switch (ordinal) {
    case 51: return "gethostbyaddr";
    case 52: return "gethostbyname";
    case 55: return "getservbyname";
    case 56: return "getservbyport";
    case 57: return "gethostname";
    case 151: return "__WSAFDIsSet";
    default: return NULL;
    }
}
