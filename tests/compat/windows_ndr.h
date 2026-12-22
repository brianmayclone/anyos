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

// A counted string inside a structure, and a list that the manager allocates.
typedef struct { unsigned n; uint16_t *text; } NdrBlob;
typedef struct { unsigned id; uint16_t *name; } NdrItem;
static uintptr_t ndr_heap[64];
static unsigned ndr_used, ndr_live;
static void *__stdcall ndr_allocate(size_t n) {
    unsigned words = (unsigned)((n + sizeof(uintptr_t) - 1) / sizeof(uintptr_t));
    unsigned at = __atomic_fetch_add(&ndr_used, words, __ATOMIC_SEQ_CST);
    if (at + words > sizeof ndr_heap / sizeof *ndr_heap) return NULL;
    __atomic_fetch_add(&ndr_live, 1, __ATOMIC_SEQ_CST);
    return ndr_heap + at;
}
static void __stdcall ndr_release(void *p) {
    if (p) __atomic_fetch_sub(&ndr_live, 1, __ATOMIC_SEQ_CST);
}
static unsigned __stdcall ndr_list(uintptr_t binding, unsigned id, unsigned *guid, const NdrBlob *in,
                                   unsigned *count, NdrItem **items) {
    ++ndr_calls;
    if (!binding || in->n != 3 || in->text[0] != 'a' || in->text[2] != 0x3a9 || *count || *items || guid[3])
        return 2;
    for (unsigned i = 0; i < 4; ++i)
        guid[i] = 0x01020304 * (i + id);
    if (id == 8) return 78; // no list
    NdrItem *list = ndr_allocate(2 * sizeof *list);
    list[0].id = 5;
    list[0].name = ndr_allocate(6);
    list[0].name[0] = 0xe9;
    list[0].name[1] = '!';
    list[0].name[2] = 0;
    list[1].id = 6;
    list[1].name = NULL;
    *items = list;
    *count = 2;
    return 77;
}

#define SLOT(n) ((n) * sizeof(uintptr_t)), 0
#define GAP (sizeof(uintptr_t) == 8 ? 0x40 : 0x5c) // padding before a pointer
static const uint8_t ndr_types[] = {
    0x25, 0x5c, 0x25, 0x44, 0x29, 0, SLOT(3), 0, 0,
    0x1d, 0, 8, 0, 1, 0x5b,                                               // 10: byte[8]
    0x15, 3, 16, 0, 8, 6, 6, 0x4c, 0, 0xf1, 0xff, 0x5b,                   // 16: GUID
    0xb7, 8, 0, 0, 0, 0, 0xff, 0x7f, 0, 0,                                // 28: range
    0x1b, 1, 2, 0, 0x19, 0, 0, 0, 1, 0, 5, 0x5b,                          // 38: wchar_t[n]
    0x1a, 3, sizeof(NdrBlob), 0, 0, 0, 10, 0, 0x4c, 0, 0xe0, 0xff, GAP, 0x36, 0x5c, 0x5b, // 50
    0x12, 0, 0xe2, 0xff,
    0x1a, 3, sizeof(NdrItem), 0, 0, 0, 6, 0, 8, GAP, 0x36, 0x5b, 0x12, 8, 0x25, 0x5c,     // 70
    0x21, 3, 0, 0, 0x29, 0x54, SLOT(4), 1, 0, 0xff, 0xff, 0xff, 0xff, 0, 0,               // 86
    0x4c, 0, 0xde, 0xff, 0x5c, 0x5b,
    0x11, 0x14, 2, 0, 0x12, 0, 0xe4, 0xff                                 // 108: NdrItem **
};
static const uint8_t ndr_format[] = {
    0, 0x48, 0,0,0,0, 0,0, SLOT(6), 0x32,0,0,0, 8,0,36,0, 0x47,5,
    8,7,1,0,1,0,0,0,
    0x0b,1, SLOT(1), 0,0,
    0x1b,1, SLOT(2), 2,0,
    0x48,0, SLOT(3), 8,0,
    0x50,0x21, SLOT(4), 8,0,
    0x70,0, SLOT(5), 8,0,
    0, 0x48, 0,0,0,0, 1,0, SLOT(7), 0x32,0,0,0, 8,0,36,0, 0x47,6, // 58
    8,7,1,0,1,0,0,0,
    0x48,0, SLOT(1), 8,0,
    0x12,0x41, SLOT(2), 16,0,
    0x0b,1, SLOT(3), 50,0,
    0x50,0x21, SLOT(4), 8,0,
    0x13,0x20, SLOT(5), 108,0,
    0x70,0, SLOT(6), 8,0
};
#undef SLOT
#undef GAP
static unsigned __stdcall ndr_authorize(void *spec, uintptr_t binding) {
    unsigned level = 0, service = 0;
    return spec == &ndr_spec && !RpcBindingInqAuthClientW(binding, NULL, NULL, &level, &service,
                                                         NULL) &&
           level == 6 && service == 10 ? 0 : 5;
}
static const void *const ndr_stub[] = {&ndr_spec, ndr_allocate, ndr_release, NULL, NULL, NULL, NULL, NULL, ndr_types};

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
static uintptr_t ndr_query(unsigned id, unsigned *guid, NdrBlob *in, unsigned *count, NdrItem **items) {
#ifdef _M_IX86
    uintptr_t args[] = {rpc_binding, id, (uintptr_t)guid, (uintptr_t)in, (uintptr_t)count, (uintptr_t)items};
    return NdrClientCall2(ndr_stub, ndr_format + 58, args);
#else
    return NdrClientCall2(ndr_stub, ndr_format + 58, rpc_binding, id, guid, in, count, items);
#endif
}
static int test_ndr_objects(void) {
    static RPC_MESSAGE bad;
    uint16_t text[3];
    text[0] = 'a';
    text[1] = 'b';
    text[2] = 0x3a9;
    unsigned guid[4], count = 9;
    NdrBlob in;
    in.n = 3;
    in.text = text;
    NdrItem *items = (NdrItem *)(uintptr_t)1;
    ndr_calls = ndr_used = 0;
    if (ndr_query(7, guid, &in, &count, &items) != 77 || guid[0] != 0x01020304 * 7 ||
        guid[3] != 0x01020304 * 10 || count != 2 || !items || items[0].id != 5 || !items[0].name ||
        items[0].name[0] != 0xe9 || items[0].name[2] || items[1].id != 6 || items[1].name)
        return 2387;
    // Only the client's copy is left, two blocks.
    if (ndr_live != 2) return 2388;
    ndr_release(items[0].name);
    ndr_release(items);
    if (ndr_query(8, guid, &in, &count, &items) != 78 || guid[0] != 0x01020304 * 8 || count || items ||
        ndr_live || ndr_calls != 2)
        return 2389;
    // The array must have the length that its structure states.
    static const unsigned request[] = {7, 4, 1, 3, 0x620061, 0x63};
    bad.Handle = rpc_binding;
    bad.RpcInterfaceInformation = &ndr_spec;
    bad.BufferLength = 22;
    bad.ProcNum = 1;
    if (I_RpcGetBuffer(&bad)) return 2390;
    for (unsigned i = 0; i < 22; ++i)
        ((volatile uint8_t *)bad.Buffer)[i] = ((const uint8_t *)request)[i];
    if (I_RpcSendReceive(&bad) != 1734 || I_RpcFreeBuffer(&bad) || ndr_calls != 2 || ndr_live) return 2391;
    ndr_calls = 1;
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
    static const uintptr_t manager[] = {(uintptr_t)ndr_manager, (uintptr_t)ndr_list};
    static const uint16_t offsets[] = {0, 58};
    static const void *const info[] = {ndr_stub, manager, ndr_format, offsets, NULL};
    static RPC_DISPATCH_FUNCTION dispatch[2];
    static RPC_DISPATCH_TABLE table = {2, dispatch, 0};
    static RPC_MESSAGE bad;
    dispatch[0] = dispatch[1] = NdrServerCall2;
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
    int objects = test_ndr_objects();
    if (objects) return objects;
#ifndef _M_IX86
    if (!launch_ndr_child() || ndr_calls != 2)
        return 2386;
#endif
    return RpcServerUnregisterIf(&ndr_spec, NULL, 1) ? 2385 : 0;
}
