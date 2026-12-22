// SPDX-License-Identifier: MIT
// Explicit PE32 MIDL stubs share the same local transport as interpreted NDR.
#include "ndr_explicit.h"

extern void __stdcall RaiseException(unsigned, unsigned, unsigned, const uintptr_t *);
extern uint32_t __stdcall I_RpcSendReceive(RPC_MESSAGE *);

enum { BAD_STUB_DATA = 1783, UNSUPPORTED_SYNTAX = 1730, LOCAL_NDR = 0x10,
       FLAGS_VALID = 0x8000 };

// PE32 dispatch_raised records the return address of RaiseException.
// Mark that exact site without adding private arguments to the SEH record.
// An unrelated RaiseException with the same status must continue searching.
extern const uint8_t rpc_raise_site __asm__("wxe_rpc_raise_site");
__declspec(noinline) void WIN(RpcRaiseException, 4) RpcRaiseException(uint32_t status) {
    __asm__ volatile("pushl $0\n\tpushl $0\n\tpushl $1\n\tpushl %0\n\t"
                     "calll *%1\n\twxe_rpc_raise_site:"
                     : : "r"(status), "r"(RaiseException) : "eax", "ecx", "edx", "cc", "memory");
}

typedef struct RpcFrame RpcFrame;
struct RpcFrame {
    void *outer;
    int (__cdecl *handler)(uint32_t *, RpcFrame *, void *, void *);
    void *resume[5];
    volatile uint32_t status;
};
extern uint32_t __stdcall RtlUnwind(void *, void *, void *, uint32_t);

static int __cdecl rpc_exception(uint32_t *record, RpcFrame *frame, void *context, void *dispatcher) {
    (void)context;
    (void)dispatcher;
    if (record[1] != 1 || record[3] != (uintptr_t)&rpc_raise_site || record[4])
        return 1; // ExceptionContinueSearch, including unwind notifications
    frame->status = record[0] ? record[0] : 1726;
    // Run the generated stub's finally blocks before leaving its stack.
    RtlUnwind(frame, NULL, record, 0);
    __builtin_longjmp(frame->resume, 1);
}

// Keep one boundary per dispatch. A nested call restores its caller's SEH
// chain and returns a normal failure to the transport's common cleanup.
uint32_t wxe_rpc_dispatch(RPC_DISPATCH_FUNCTION dispatch, RPC_MESSAGE *m,
                          uint32_t (__stdcall *check)(void *, uintptr_t)) {
    RpcFrame frame;
    __asm__ volatile("movl %%fs:0,%0" : "=r"(frame.outer));
    frame.handler = rpc_exception;
    if (!__builtin_setjmp(frame.resume)) {
        __asm__ volatile("movl %0,%%fs:0" : : "r"(&frame) : "memory");
        frame.status = check ? check(m->RpcInterfaceInformation, m->Handle) : 0;
        if (!frame.status) dispatch(m);
    }
    __asm__ volatile("movl %0,%%fs:0" : : "r"(frame.outer) : "memory");
    return frame.status;
}

static void initialize(RPC_MESSAGE *m, MIDL_STUB_MESSAGE *s, const MIDL_STUB_DESC *desc) {
    // Older MIDL stubs allocate a shorter structure on their stack.
    __builtin_memset(s, 0, offsetof(MIDL_STUB_MESSAGE, extension));
    s->RpcMsg = m;
    s->StubDesc = desc;
    s->pfnAllocate = desc->pfnAllocate;
    s->pfnFree = desc->pfnFree;
    s->dwDestContext = 2; // MSHCTX_DIFFERENTMACHINE
}

void WIN(NdrClientInitializeNew, 16) NdrClientInitializeNew(
        RPC_MESSAGE *m, MIDL_STUB_MESSAGE *s, const MIDL_STUB_DESC *desc, uint32_t proc) {
    if (!m || !s || !desc || proc >= FLAGS_VALID) {
        RpcRaiseException(BAD_STUB_DATA);
        return;
    }
    *m = (RPC_MESSAGE){0};
    m->ProcNum = proc | FLAGS_VALID;
    m->DataRepresentation = LOCAL_NDR;
    m->RpcInterfaceInformation = (void *)desc->RpcInterfaceInformation;
    initialize(m, s, desc);
    s->IsClient = 1;
}

static void bind_buffer(MIDL_STUB_MESSAGE *s) {
    RPC_MESSAGE *m = s->RpcMsg;
    if ((m->BufferLength && !m->Buffer) || m->BufferLength > WXE_RPC_MAX_BYTES ||
        m->BufferLength > UINTPTR_MAX - (uintptr_t)m->Buffer) {
        RpcRaiseException(BAD_STUB_DATA);
        return;
    }
    s->Buffer = s->BufferStart = m->Buffer;
    s->BufferLength = m->BufferLength;
    s->BufferEnd = (uint8_t *)((uintptr_t)m->Buffer + m->BufferLength);
    s->PointerBufferMark = s->BufferMark = NULL;
}

uint8_t *WIN(NdrServerInitializeNew, 12) NdrServerInitializeNew(
        RPC_MESSAGE *m, MIDL_STUB_MESSAGE *s, const MIDL_STUB_DESC *desc) {
    if (!m || !s || !desc) {
        RpcRaiseException(BAD_STUB_DATA);
        return NULL;
    }
    initialize(m, s, desc);
    bind_buffer(s);
    return NULL;
}

uint8_t *WIN(NdrGetBuffer, 12) NdrGetBuffer(MIDL_STUB_MESSAGE *s, uint32_t size,
                                          uintptr_t binding) {
    if (!s || !s->RpcMsg || !s->IsClient || s->fBufferValid || size > WXE_RPC_MAX_BYTES) {
        RpcRaiseException(BAD_STUB_DATA);
        return NULL;
    }
    RPC_MESSAGE *m = s->RpcMsg;
    m->Handle = binding;
    m->BufferLength = size;
    uint32_t status = I_RpcGetBuffer(m);
    if (status) {
        RpcRaiseException(status);
        return NULL;
    }
    s->fBufferValid = 1;
    bind_buffer(s);
    return s->Buffer;
}

uint8_t *WIN(NdrSendReceive, 8) NdrSendReceive(MIDL_STUB_MESSAGE *s, uint8_t *end) {
    if (!s || !s->RpcMsg || !s->IsClient || !s->fBufferValid) {
        RpcRaiseException(BAD_STUB_DATA);
        return NULL;
    }
    RPC_MESSAGE *m = s->RpcMsg;
    uintptr_t base = (uintptr_t)m->Buffer, pos = (uintptr_t)end;
    if (!base || pos < base || pos - base > m->BufferLength) {
        RpcRaiseException(BAD_STUB_DATA);
        return NULL;
    }
    // Buffer sizing includes worst-case alignment. Send only marshalled bytes.
    m->BufferLength = pos - base;
    uint32_t status = I_RpcSendReceive(m);
    if (status) {
        // The transport still owns the request until the stub's finally block.
        RpcRaiseException(status);
        return NULL;
    }
    bind_buffer(s);
    return NULL;
}

void WIN(NdrConvert, 8) NdrConvert(MIDL_STUB_MESSAGE *s, const uint8_t *format) {
    (void)format;
    // ncalrpc transports local NDR32 only. Never silently reinterpret foreign data.
    if (!s || !s->RpcMsg)
        RpcRaiseException(BAD_STUB_DATA);
    else if ((s->RpcMsg->DataRepresentation & 0xffff) != LOCAL_NDR)
        RpcRaiseException(UNSUPPORTED_SYNTAX);
}

void WIN(NdrFreeBuffer, 4) NdrFreeBuffer(MIDL_STUB_MESSAGE *s) {
    if (!s || !s->IsClient || !s->fBufferValid) return;
    uint32_t status = I_RpcFreeBuffer(s->RpcMsg);
    if (status) {
        RpcRaiseException(status);
        return;
    }
    s->fBufferValid = 0;
    s->Buffer = s->BufferStart = s->BufferEnd = NULL;
    s->PointerBufferMark = s->BufferMark = NULL;
    s->BufferLength = 0;
}
