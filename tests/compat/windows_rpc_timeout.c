// SPDX-License-Identifier: MIT
// A request nested inside the dispatch callback must not monopolize the listener.
#include "../../libs/libwxecore/win32/rpc.h"
#define API __declspec(dllimport) unsigned __stdcall
API RpcServerUseProtseqEpA(const char *, unsigned, const char *, const void *);
API RpcServerRegisterIf(RPC_SERVER_INTERFACE *, const void *, void *);
API RpcStringBindingComposeA(const char *, const char *, const char *, const char *, const char *, char **);
API RpcBindingFromStringBindingA(const char *, uintptr_t *);
API RpcStringFreeA(char **);
API RpcServerUseProtseqEpW(const uint16_t *, unsigned, const uint16_t *, const void *);
API RpcServerRegisterIf2(RPC_SERVER_INTERFACE *, const void *, void *, unsigned, unsigned, unsigned,
                         void *);
API RpcServerListen(unsigned, unsigned, int);
API RpcBindingFromStringBindingW(const uint16_t *, uintptr_t *);
API RpcBindingSetOption(uintptr_t, unsigned, uintptr_t);
API RpcBindingInqOption(uintptr_t, unsigned, uintptr_t *);
API RpcBindingFree(uintptr_t *);
API RpcBindingCopy(uintptr_t, uintptr_t *);
API RpcBindingToStringBindingW(uintptr_t, uint16_t **);
API RpcStringFreeW(uint16_t **);
API RpcBindingSetAuthInfoW(uintptr_t, const uint16_t *, unsigned, unsigned, void *, unsigned);
API RpcBindingInqAuthClientW(uintptr_t, void **, uint16_t **, unsigned *, unsigned *, unsigned *);
API RpcMgmtStopServerListening(uintptr_t);
API RpcMgmtWaitServerListen(void);
API RpcServerUnregisterIf(void *, const void *, int);
API I_RpcSendReceive(RPC_MESSAGE *);
__declspec(dllimport) void __stdcall Sleep(unsigned);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
static uintptr_t binding;
static void __stdcall dispatch(RPC_MESSAGE *);
static RPC_DISPATCH_FUNCTION functions[] = {dispatch};
static RPC_DISPATCH_TABLE table = {1, functions, 0};
static RPC_SERVER_INTERFACE spec = {sizeof(RPC_SERVER_INTERFACE),
                                    {{0xe3, 0x68, 0x39, 0x91, 0x5f, 0x25, 0x44, 0x46, 0x9c, 0x1e,
                                      0x74, 0x1e, 0x85, 0x9b, 0x46, 0xb7},
                                     1,
                                     0},
                                    {{0x04, 0x5d, 0x88, 0x8a, 0xeb, 0x1c, 0xc9, 0x11, 0x9f, 0xe8,
                                      0x08, 0x00, 0x2b, 0x10, 0x48, 0x60},
                                     2,
                                     0},
                                    &table,
                                    0,
                                    NULL,
                                    NULL,
                                    NULL,
                                    0};
static unsigned exchange(unsigned arg, unsigned expected) {
    RPC_MESSAGE m = {0};
    m.Handle = binding;
    m.BufferLength = 4;
    m.RpcInterfaceInformation = &spec;
    m.DataRepresentation = 0x10;
    if (I_RpcGetBuffer(&m))
        return 1;
    *(unsigned *)m.Buffer = arg;
    unsigned status = I_RpcSendReceive(&m);
    int ok = status == expected && m.BufferLength == 4 &&
             *(unsigned *)m.Buffer == (expected ? arg : arg + 1);
    return I_RpcFreeBuffer(&m) || !ok;
}
static void __stdcall dispatch(RPC_MESSAGE *m) {
    unsigned arg = *(unsigned *)m->Buffer;
    // Check the effective authentication on the receiving side of the local call.
    if (arg == 50 || arg == 51) {
        unsigned level = 0, service = 0, authz = 1;
        unsigned status = RpcBindingInqAuthClientW(m->Handle, NULL, NULL, &level, &service, &authz);
        if (arg == 50 ? (status || level != 6 || service != 10 || authz) : status != 1746)
            return;
    }
    if (arg == 7 && exchange(23, 0))
        return;
    if (arg == 13)
        Sleep(180);
    if (*(unsigned *)m->Buffer != arg || I_RpcGetBuffer(m))
        return;
    *(unsigned *)m->Buffer = arg + 1;
}
static int same_endpoint(uintptr_t id) {
    static const uint16_t expected[] = L"ncalrpc:[WXE_deadline]";
    uint16_t *text = NULL;
    if (RpcBindingToStringBindingW(id, &text) || !text)
        return 0;
    unsigned i = 0;
    while (expected[i] && text[i] == expected[i])
        ++i;
    int equal = text[i] == expected[i];
    return !RpcStringFreeW(&text) && equal;
}
void mainCRTStartup(void) {
    uintptr_t timeout = 99;
    if (RpcServerUseProtseqEpA("ncacn_ip_tcp", 2, "1234", NULL) != 1703 ||
        RpcServerUseProtseqEpA("ncalrpc", 2, NULL, NULL) != 1706 ||
        RpcServerUseProtseqEpA("ncalrpc", 2, "bad/name", NULL) != 1706)
        ExitProcess(9);
    if (RpcServerUseProtseqEpA("NCALRPC", 2, "WXE_deadline", NULL) ||
        RpcServerUseProtseqEpW(L"ncalrpc", 2, L"WXE_deadline", NULL) != 1740)
        ExitProcess(10);
    if (RpcServerRegisterIf(NULL, NULL, NULL) != 87 ||
        RpcServerRegisterIf(&spec, &spec.InterfaceId, NULL) != 1764 ||
        RpcServerRegisterIf(&spec, NULL, NULL) ||
        RpcServerRegisterIf2(&spec, NULL, NULL, 0, 2, 16, NULL) != 1711)
        ExitProcess(11);
    if (RpcServerListen(1, 2, 1))
        ExitProcess(1);
    if (RpcBindingFromStringBindingW(L"ncalrpc:[WXE_deadline]", &binding) || RpcBindingFree(&binding))
        ExitProcess(2);
    char *text = (char *)1;
    if (RpcStringBindingComposeA(NULL, "ncalrpc", "remote", "ep", NULL, &text) != 1707 || text ||
        RpcStringBindingComposeA(NULL, "ncalrpc", NULL, "bad]", NULL, &text) != 1706 ||
        RpcStringBindingComposeA(NULL, "ncalrpc", NULL, "ep", "option", &text) != 1764 ||
        RpcBindingFromStringBindingA("ncacn_ip_tcp:[1234]", &binding) != 1700 || binding ||
        RpcBindingFromStringBindingA("ncalrpc:[bad", &binding) != 1706 || binding)
        ExitProcess(12);
    if (RpcStringBindingComposeA(NULL, "NCALRPC", NULL, "WXE_deadline", NULL, &text) || !text)
        ExitProcess(13);
    static const char expected[] = "ncalrpc:[WXE_deadline]";
    for (unsigned i = 0; i < sizeof expected; ++i)
        if (text[i] != expected[i])
            ExitProcess(14);
    if (RpcBindingFromStringBindingA(text, &binding) || RpcStringFreeA(&text) || text ||
        RpcStringFreeA(&text) || RpcStringFreeA(NULL) != 87)
        ExitProcess(15);
    if (RpcBindingInqOption(binding, 12, &timeout) || timeout ||
        RpcBindingSetOption(binding, 12, 1000) || RpcBindingInqOption(binding, 12, &timeout) ||
        timeout != 1000 || RpcBindingSetOption(binding, 123, 1) != 1764)
        ExitProcess(3);
    if (exchange(7, 0))
        ExitProcess(4);
    if (RpcBindingSetOption(binding, 12, 30) || exchange(13, 1818))
        ExitProcess(5);
    if (RpcBindingSetOption(binding, 12, UINT32_MAX) || exchange(17, 0))
        ExitProcess(6);
    Sleep(200);
    if (RpcBindingSetOption(binding, 12, 0) || exchange(42, 0))
        ExitProcess(7);
    // A copy keeps its options and works after the original is gone.
    uintptr_t first = binding, copy = 1;
    if (RpcBindingCopy(0, &copy) != 1702 || copy ||
        RpcBindingSetAuthInfoW(first, NULL, 6, 10, NULL, 0) ||
        RpcBindingSetOption(first, 12, 1000) || RpcBindingCopy(first, &copy) || !copy || copy == first ||
        RpcBindingSetOption(first, 12, 5) || RpcBindingInqOption(copy, 12, &timeout) || timeout != 1000 ||
        RpcBindingSetAuthInfoW(first, NULL, 0, 0, NULL, 0) || RpcBindingFree(&first) || first)
        ExitProcess(16);
    first = 1;
    if (RpcBindingCopy(binding, &first) != 1702 || first || RpcBindingCopy(copy, NULL) != 87)
        ExitProcess(17);
    binding = copy;
    if (!same_endpoint(binding) || exchange(50, 0))
        ExitProcess(18);
    // Reverse the order. Changing and freeing the new copy must leave its source intact.
    if (RpcBindingCopy(binding, &copy) || !copy || copy == binding ||
        RpcBindingSetOption(copy, 12, 2000) || RpcBindingInqOption(copy, 12, &timeout) ||
        timeout != 2000 || RpcBindingSetAuthInfoW(copy, NULL, 0, 0, NULL, 0))
        ExitProcess(19);
    first = binding;
    binding = copy;
    if (exchange(51, 0) || RpcBindingFree(&copy) || copy)
        ExitProcess(20);
    binding = first;
    if (!same_endpoint(binding) || RpcBindingInqOption(binding, 12, &timeout) ||
        timeout != 1000 || exchange(50, 0))
        ExitProcess(21);
    if (RpcBindingFree(&binding) || RpcMgmtStopServerListening(0) || RpcMgmtWaitServerListen() ||
        RpcServerUnregisterIf(&spec, NULL, 1))
        ExitProcess(8);
    ExitProcess(0);
}
