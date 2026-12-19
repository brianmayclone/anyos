// SPDX-License-Identifier: MIT
// A request nested inside the dispatch callback must not monopolize the listener.
#include "../../libs/libwxecore/win32/rpc.h"
#define API __declspec(dllimport) unsigned __stdcall
API RpcServerUseProtseqEpW(const uint16_t *, unsigned, const uint16_t *, const void *);
API RpcServerRegisterIf2(RPC_SERVER_INTERFACE *, const void *, void *, unsigned, unsigned, unsigned,
                         void *);
API RpcServerListen(unsigned, unsigned, int);
API RpcBindingFromStringBindingW(const uint16_t *, uintptr_t *);
API RpcBindingSetOption(uintptr_t, unsigned, uintptr_t);
API RpcBindingInqOption(uintptr_t, unsigned, uintptr_t *);
API RpcBindingFree(uintptr_t *);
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
    if (arg == 7 && exchange(23, 0))
        return;
    if (arg == 13)
        Sleep(180);
    if (*(unsigned *)m->Buffer != arg || I_RpcGetBuffer(m))
        return;
    *(unsigned *)m->Buffer = arg + 1;
}
void mainCRTStartup(void) {
    uintptr_t timeout = 99;
    if (RpcServerUseProtseqEpW(L"ncalrpc", 2, L"WXE_deadline", NULL) ||
        RpcServerRegisterIf2(&spec, NULL, NULL, 0, 2, 16, NULL) || RpcServerListen(1, 2, 1))
        ExitProcess(1);
    if (RpcBindingFromStringBindingW(L"ncalrpc:[WXE_deadline]", &binding))
        ExitProcess(2);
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
    if (RpcBindingFree(&binding) || RpcMgmtStopServerListening(0) || RpcMgmtWaitServerListen() ||
        RpcServerUnregisterIf(&spec, NULL, 1))
        ExitProcess(8);
    ExitProcess(0);
}
