// SPDX-License-Identifier: MIT
// Exercise both halves of a generated NDR32 string call over the local RPC service.
#include "../../libs/libwxecore/win32/ndr_explicit.h"
#define API unsigned __stdcall
API I_RpcSendReceive(RPC_MESSAGE *);
API RpcServerUseProtseqEpA(const char *, unsigned, const char *, const void *);
API RpcServerRegisterIf(RPC_SERVER_INTERFACE *, const void *, void *);
API RpcServerListen(unsigned, unsigned, int);
API RpcBindingFromStringBindingA(const char *, uintptr_t *);
API RpcBindingFree(uintptr_t *);
API RpcMgmtStopServerListening(uintptr_t);
API RpcMgmtWaitServerListen(void);
API RpcServerUnregisterIf(void *, const void *, int);
__declspec(noreturn) void __stdcall ExitProcess(unsigned);
void __stdcall NdrConformantStringBufferSize(MIDL_STUB_MESSAGE *, u8 *, const u8 *);
u8 *__stdcall NdrConformantStringMarshall(MIDL_STUB_MESSAGE *, u8 *, const u8 *);
u8 *__stdcall NdrConformantStringUnmarshall(MIDL_STUB_MESSAGE *, u8 **, const u8 *, u8);

void __stdcall NdrPointerBufferSize(MIDL_STUB_MESSAGE *, u8 *, const u8 *);
u8 *__stdcall NdrPointerMarshall(MIDL_STUB_MESSAGE *, u8 *, const u8 *);
void __stdcall NdrPointerFree(MIDL_STUB_MESSAGE *, u8 *, const u8 *);

// FC_RP [allocated_on_stack, pointer_deref] -> FC_UP [simple_pointer] -> FC_C_CSTRING
static const u8 stack_ptr[] = {0x11, 0x14, 2, 0, 0x12, 8, 0x22, 0x5c};
static u8 format[] = {0x22, 0x5c};
static u8 memory[64];
static unsigned allocations, releases;
static void *__stdcall allocate(size_t n) {
    if (n > sizeof memory || allocations != releases) ExitProcess(15);
    ++allocations;
    return memory;
}
static void __stdcall release(void *p) {
    if (p != memory || releases >= allocations) ExitProcess(16);
    ++releases;
}
static void __stdcall dispatch(RPC_MESSAGE *m);
static RPC_DISPATCH_FUNCTION functions[] = {dispatch, dispatch, dispatch, dispatch, dispatch, dispatch, dispatch};
static RPC_DISPATCH_TABLE table = {7, functions, 0};
static RPC_SERVER_INTERFACE spec = {
    sizeof spec, {{0x12, 0x98, 0x31, 0x7d, 0x01, 0x23, 0x96, 0x42,
                   0x83, 0x70, 0x14, 0x46, 0x75, 0x24, 0x26, 0x09}, 1, 0},
    {{4, 0x5d, 0x88, 0x8a, 0xeb, 0x1c, 0xc9, 0x11, 0x9f, 0xe8, 8, 0, 0x2b, 0x10, 0x48, 0x60},
     2, 0}, &table, 0, NULL, NULL, NULL, 0
};
static const MIDL_STUB_DESC desc = {
    .RpcInterfaceInformation = &spec, .pfnAllocate = allocate, .pfnFree = release,
    .pFormatTypes = format, .Version = 0x50002
};
static u8 request[] = "probe";
static void __stdcall dispatch(RPC_MESSAGE *m) {
    MIDL_STUB_MESSAGE stub;
    NdrServerInitializeNew(m, &stub, &desc);
    if (stub.IsClient || stub.RpcMsg != m) ExitProcess(10);
    if (!m->ProcNum) {
        u8 *s = NULL;
        NdrConformantStringUnmarshall(&stub, &s, format, 0);
        if (!s || stub.Buffer != (u8 *)m->Buffer + m->BufferLength) ExitProcess(11);
        for (unsigned i = 0; i < sizeof request; ++i)
            if (s[i] != request[i]) ExitProcess(12);
        if (s != stub.BufferStart + 12) ExitProcess(17);
        NdrPointerFree(&stub, s, stack_ptr + 4);
        if (allocations || releases) ExitProcess(18);
    } else if (m->BufferLength) ExitProcess(13);
    if (m->ProcNum >= 4) {
        // Generated void stubs return the cursor delta without I_RpcGetBuffer.
        m->BufferLength = (unsigned)(stub.Buffer - (u8 *)m->Buffer);
        if (m->ProcNum == 5) m->BufferLength = 1;
        if (m->ProcNum == 6) m->Buffer = memory;
        return;
    }
    if (m->ProcNum >= 2) {
        u8 *text = NULL;
        if (m->ProcNum == 2) {
            text = allocate(sizeof request);
            for (unsigned i = 0; i < sizeof request; ++i) text[i] = request[i];
        }
        stub.BufferLength = 0;
        NdrPointerBufferSize(&stub, (u8 *)&text, stack_ptr);
        if (stub.BufferLength != (text ? 16 + sizeof request : 4)) ExitProcess(19);
        m->BufferLength = stub.BufferLength;
        if (I_RpcGetBuffer(m)) ExitProcess(20);
        stub.Buffer = m->Buffer;
        NdrPointerMarshall(&stub, (u8 *)&text, stack_ptr);
        if (stub.Buffer != (u8 *)m->Buffer + m->BufferLength) ExitProcess(21);
        NdrPointerFree(&stub, (u8 *)&text, stack_ptr);
        if (allocations != releases) ExitProcess(22);
        return;
    }
    m->BufferLength = 4;
    if (I_RpcGetBuffer(m)) ExitProcess(14);
    *(unsigned *)m->Buffer = 123 + m->ProcNum;
}
void mainCRTStartup(void) {
    uintptr_t binding;
    if (RpcServerUseProtseqEpA("ncalrpc", 1, "WXE_ndr", NULL) ||
        RpcServerRegisterIf(&spec, NULL, NULL) || RpcServerListen(1, 1, 1) ||
        RpcBindingFromStringBindingA("ncalrpc:[WXE_ndr]", &binding)) ExitProcess(1);
    // A truncated request must fault only this call. Reuse the same worker below.
    {
        RPC_MESSAGE bad;
        MIDL_STUB_MESSAGE stub;
        NdrClientInitializeNew(&bad, &stub, &desc, 0);
        NdrGetBuffer(&stub, 1, binding);
        stub.Buffer[0] = 0;
        if (I_RpcSendReceive(&bad) != 1783) ExitProcess(27);
        NdrFreeBuffer(&stub);
    }
    for (unsigned proc = 0; proc < 4; ++proc) {
        RPC_MESSAGE m;
        MIDL_STUB_MESSAGE stub;
        NdrClientInitializeNew(&m, &stub, &desc, proc);
        if (!stub.IsClient || stub.RpcMsg != &m) ExitProcess(2);
        stub.BufferLength = 0;
        if (!proc) NdrConformantStringBufferSize(&stub, request, format);
        NdrGetBuffer(&stub, stub.BufferLength, binding);
        if (!proc) NdrConformantStringMarshall(&stub, request, format);
        NdrSendReceive(&stub, stub.Buffer);
        if (proc >= 2) {
            if (m.BufferLength != (proc == 2 ? 16 + sizeof request : 4) ||
                !stub.Buffer || (!!*(unsigned *)stub.Buffer != (proc == 2))) ExitProcess(23);
            stub.Buffer += 4;
            if (proc == 2) {
                u8 original[sizeof request];
                for (unsigned i = 0; i < sizeof original; ++i) original[i] = 0xcc;
                u8 *out = original;
                NdrConformantStringUnmarshall(&stub, &out, format, 0);
                if (out != memory || stub.Buffer != stub.BufferEnd) ExitProcess(24);
                NdrFreeBuffer(&stub);
                for (unsigned i = 0; i < sizeof request; ++i)
                    if (original[i] != 0xcc || out[i] != request[i]) ExitProcess(25);
                NdrPointerFree(&stub, out, stack_ptr + 4);
            } else {
                NdrFreeBuffer(&stub);
            }
            if (allocations != 2 || releases != 2) ExitProcess(26);
            continue;
        }
        if (m.BufferLength != 4 || !stub.Buffer || *(unsigned *)stub.Buffer != 123 + proc)
            ExitProcess(3);
        NdrFreeBuffer(&stub);
    }
    for (unsigned proc = 4; proc <= 6; ++proc) {
        RPC_MESSAGE m;
        MIDL_STUB_MESSAGE stub;
        NdrClientInitializeNew(&m, &stub, &desc, proc);
        NdrGetBuffer(&stub, 0, binding);
        if (proc == 4) {
            NdrSendReceive(&stub, stub.Buffer);
            if (m.BufferLength || stub.BufferStart != stub.BufferEnd) ExitProcess(28);
        } else if (I_RpcSendReceive(&m) != 1783) {
            ExitProcess(29);
        }
        NdrFreeBuffer(&stub);
    }
    if (RpcBindingFree(&binding) || RpcMgmtStopServerListening(0) ||
        RpcMgmtWaitServerListen() || RpcServerUnregisterIf(&spec, NULL, 1)) ExitProcess(4);
    ExitProcess(0);
}
