// SPDX-License-Identifier: MIT
// A test interface with an explicit binding, an input UTF-16 string,
// a counted in/out string, a count passed after it, and an output DWORD.
#pragma once
__declspec(dllimport) uintptr_t __cdecl NdrClientCall2(const void *, const uint8_t *, ...);
__declspec(dllimport) void __stdcall NdrServerCall2(RPC_MESSAGE *);

static RPC_SERVER_INTERFACE ndr_spec;
static unsigned ndr_calls;
static unsigned __stdcall ndr_manager(uintptr_t binding, const uint16_t *input,
                                      uint16_t *text, unsigned capacity, unsigned *out) {
    ++ndr_calls;
    if (!binding || input[0] != 'A' || input[1] != 0x3a9 || input[2] ||
        capacity != 8 || text[0] != 'B' || text[1])
        return 2;
    text[1] = input[1];
    text[2] = '!';
    text[3] = 0;
    *out = 0x87654321;
    return 345;
}

#define SLOT(n) ((n) * sizeof(uintptr_t)), 0
static const uint8_t ndr_types[] = {0x25, 0x5c, 0x25, 0x44, 0x29, 0, SLOT(3), 0, 0};
static const uint8_t ndr_format[] = {
    0, 0x48, 0,0,0,0, 0,0, SLOT(6), 0x32,0,0,0, 8,0,36,0, 0x47,5,
    8,7,1,0,1,0,0,0,
    0x0b,1, SLOT(1), 0,0,
    0x1b,1, SLOT(2), 2,0,
    0x48,0, SLOT(3), 8,0,
    0x50,0x21, SLOT(4), 8,0,
    0x70,0, SLOT(5), 8,0
};
#undef SLOT
static unsigned __stdcall ndr_authorize(void *spec, uintptr_t binding) {
    unsigned level = 0, service = 0;
    return spec == &ndr_spec && !RpcBindingInqAuthClientW(binding, NULL, NULL, &level, &service,
                                                         NULL) &&
           level == 6 && service == 10 ? 0 : 5;
}
static const void *const ndr_stub[] = {&ndr_spec, NULL, NULL, NULL, NULL, NULL, NULL, NULL, ndr_types};

static void ndr_interface(void) {
    for (unsigned i = 0; i < sizeof ndr_spec; ++i)
        ((volatile uint8_t *)&ndr_spec)[i] = ((const uint8_t *)&rpc_spec)[i];
    ndr_spec.InterfaceId.uuid[0] ^= 0x7f;
}
static int ndr_request(void) {
    uint16_t input[] = {'A',0x3a9,0}, text[8];
    text[0] = 'B';
    text[1] = 0;
    unsigned out = 0;
#ifdef _M_IX86
    uintptr_t args[] = {rpc_binding, (uintptr_t)input, (uintptr_t)text, 8, (uintptr_t)&out};
    uintptr_t result = NdrClientCall2(ndr_stub, ndr_format, args);
#else
    uintptr_t result = NdrClientCall2(ndr_stub, ndr_format, rpc_binding, input, text, 8, &out);
#endif
    if (result != 345 || out != 0x87654321 ||
        text[0] != 'B' || text[1] != 0x3a9 || text[2] != '!' || text[3])
        return 2384;
    return 0;
}
#ifdef _M_IX86
static int ndr_child(void) {
    ndr_interface();
    if (RpcBindingFromStringBindingW(L"ncalrpc:[WXE_rpc_check]", &rpc_binding) ||
        RpcBindingSetAuthInfoW(rpc_binding, NULL, 6, 10, NULL, 0) || ndr_request() ||
        RpcBindingFree(&rpc_binding))
        return 81;
    return 80;
}
#else
static int launch_ndr_child(void);
#endif
static int test_ndr(void) {
    static const uintptr_t manager[] = {(uintptr_t)ndr_manager};
    static const uint16_t offsets[] = {0};
    static const void *const info[] = {ndr_stub, manager, ndr_format, offsets, NULL};
    static RPC_DISPATCH_FUNCTION dispatch[1];
    static RPC_DISPATCH_TABLE table = {1, dispatch, 0};
    static RPC_MESSAGE bad;
    dispatch[0] = NdrServerCall2;
    ndr_interface();
    ndr_spec.DispatchTable = &table;
    ndr_spec.InterpreterInfo = info;
    ndr_calls = 0;
    if (RpcServerRegisterIf2(&ndr_spec, NULL, NULL, 8 | 32, 1, 512, ndr_authorize))
        return 2381;
    // A truncated request must never reach the manager.
    bad.Handle = rpc_binding;
    bad.RpcInterfaceInformation = &ndr_spec;
    bad.BufferLength = 4;
    bad.ProcNum = 0;
    if (I_RpcGetBuffer(&bad))
        return 2382;
    *(unsigned *)bad.Buffer = 0xffffffffu;
    if (I_RpcSendReceive(&bad) != 1783 || I_RpcFreeBuffer(&bad) || ndr_calls)
        return 2383;
    if (ndr_request() || ndr_calls != 1)
        return 2384;
#ifndef _M_IX86
    if (!launch_ndr_child() || ndr_calls != 2)
        return 2386;
#endif
    return RpcServerUnregisterIf(&ndr_spec, NULL, 1) ? 2385 : 0;
}
