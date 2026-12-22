// SPDX-License-Identifier: MIT
// Interpreted NDR32, using the local RPCRT4 transport.
#include "rpc.h"
#include "dispatcher.h"

typedef uintptr_t Word;
typedef struct {
    const RPC_SERVER_INTERFACE *spec;
    void *(__stdcall *allocate)(size_t);
    void (__stdcall *release)(void *);
    const void *implicit, *rundown, *generic, *expr, *xmit;
    const uint8_t *types;
} Stub;
typedef struct {
    const Stub *stub;
    const Word *managers;
    const uint8_t *procedures;
    const uint16_t *offsets;
    const void *thunks;
} Interpreter;

enum { BAD_STUB = 1783, UNSUPPORTED_TYPE = 1732, OUT_OF_MEMORY = 14, BAD_BOUND = 1734 };

#include <stdarg.h>

enum {
    IN = 8, OUT = 16, RETVAL = 32, BASE = 64, SIMPLE_REF = 256,
    FC_LONG = 8, FC_HYPER = 11, FC_STRUCT = 0x15, FC_WSTRING = 0x25,
    FC_CARRAY = 0x1b, FC_RANGE = 0xb7, FC_UP = 0x12,
    MAX_PARAMS = 20, MAX_WORDS = 24
};

typedef struct {
    unsigned flags, slot, kind, nullable;
    const uint8_t *type;
    unsigned maximum, actual;
    const uint8_t *payload;
    void *storage;
} Param;
typedef struct {
    Word args[MAX_WORDS];
    Param params[MAX_PARAMS];
    unsigned count, words, proc;
} Frame;
typedef struct {
    uint8_t *data;
    unsigned size, pos;
} Stream;

static unsigned word16(const uint8_t *p) { return p[0] | p[1] << 8; }
static unsigned word32(const uint8_t *p) { return word16(p) | word16(p + 2) << 16; }
static void put32(uint8_t *p, unsigned x) {
    for (unsigned i = 0; i < 4; ++i)
        p[i] = x >> (8 * i);
}
static void bytes(void *dst, const void *src, unsigned len) {
    for (unsigned i = 0; i < len; ++i)
        ((uint8_t *)dst)[i] = ((const uint8_t *)src)[i];
}
static uint8_t *take(Stream *s, unsigned align, unsigned n, int writing) {
    unsigned at = (s->pos + align - 1) & ~(align - 1);
    if (at > s->size || n > s->size - at)
        return NULL;
    if (writing)
        while (s->pos < at)
            s->data[s->pos++] = 0;
    s->pos = at + n;
    return s->data + at;
}

// Compiled MIDL metadata belongs to the local module. The peer sends only
// NDR data. It cannot provide a routine address, argument offset or pointer.
static unsigned describe(Frame *f, const Stub *stub, const uint8_t *fmt) {
    // Oi2, explicit primitive binding at stack offset 0, extension header.
    if (!stub || !stub->spec || !fmt || fmt[0] || fmt[1] != 0x48 ||
        word32(fmt + 10) != 0x32 || !(fmt[18] & 0x40) ||
        (fmt[20] != 8 && fmt[20] != 10))
        return UNSUPPORTED_TYPE;
    f->proc = word16(fmt + 6);
    f->count = fmt[19];
    f->words = word16(fmt + 8) / sizeof(Word);
    if (!f->count || f->count > MAX_PARAMS || f->words < 2 || f->words > MAX_WORDS ||
        word16(fmt + 8) % sizeof(Word))
        return BAD_STUB;
    unsigned next = 1;
    const uint8_t *d = fmt + 20 + fmt[20];
    for (unsigned i = 0; i < f->count; ++i, d += 6) {
        Param *p = &f->params[i];
        p->flags = word16(d);
        p->slot = next++;
        p->type = NULL;
        p->nullable = 0;
        p->maximum = p->actual = 0;
        p->storage = NULL;
        p->payload = NULL;
        if (word16(d + 2) != p->slot * sizeof(Word) ||
            !!(p->flags & RETVAL) != (i + 1 == f->count))
            return BAD_STUB;
        if (p->flags & BASE) {
            p->kind = word16(d + 4);
            if ((p->kind == FC_LONG || p->kind == 9) &&
                (p->flags == 0x48 || p->flags == 0x70 || p->flags == 0x2150 || p->flags == 0x158))
                continue;
            if (p->kind == FC_HYPER && p->flags == 0x48) {
                if (sizeof(Word) == 4)
                    ++next;
                continue;
            }
            return UNSUPPORTED_TYPE;
        }
        if (!stub->types)
            return BAD_STUB;
        const uint8_t *t = stub->types + word16(d + 4);
        if (t[0] == FC_UP && t[1] == 8 && t[2] == FC_WSTRING && p->flags == 0x0b) {
            t += 2;
            p->nullable = 1;
        }
        p->type = t;
        p->kind = t[0];
        if (t[0] == FC_WSTRING && (p->nullable || p->flags == 0x10b || p->flags == 0x11b)) {
            if ((t[1] == 0x5c && !(p->flags & OUT)) ||
                (t[1] == 0x44 && (t[2] == 0x28 || t[2] == 0x29) && !t[3]))
                continue;
        }
        if (t[0] == FC_RANGE && t[1] == FC_LONG && p->flags == 0x88)
            continue;
        if (t[0] == FC_CARRAY && p->flags == 0x13 && t[1] == 1 && word16(t + 2) == 2 &&
            t[4] == 0x29 && !t[5] && t[10] == 5 && t[11] == 0x5b)
            continue;
        // A pointer-free GUID with an embedded eight-byte array.
        if (t[0] == FC_STRUCT && p->flags == 0x10a && t[1] == 3 && word16(t + 2) == 16 &&
            t[4] == FC_LONG && t[5] == 6 && t[6] == 6 && t[7] == 0x4c && t[11] == 0x5b) {
            const uint8_t *a = t + 9 + (int16_t)word16(t + 9);
            if (a[0] == 0x1d && !a[1] && word16(a + 2) == 8 && a[4] == 1 && a[5] == 0x5b)
                continue;
        }
        return UNSUPPORTED_TYPE;
    }
    return next == f->words ? 0 : BAD_STUB;
}

static int correlated(const Frame *f, const Param *p, unsigned *n) {
    unsigned offset = word16(p->type + (p->kind == FC_WSTRING ? 4 : 6));
    for (unsigned i = 0; i < f->count; ++i) {
        const Param *bound = &f->params[i];
        if (bound->slot * sizeof(Word) == offset &&
            (bound->flags == 0x48 || bound->kind == FC_RANGE) && bound->kind != FC_HYPER) {
            *n = (unsigned)f->args[bound->slot];
            return *n <= WXE_RPC_MAX_BYTES / 2;
        }
    }
    return 0;
}
static unsigned width(const Param *p) {
    return p->kind == FC_STRUCT ? 16 : p->kind == FC_HYPER ? 8 : 4;
}
static void *scalar(Frame *f, Param *p) {
    Word *slot = &f->args[p->slot];
    return p->flags & SIMPLE_REF ? (void *)*slot : slot;
}
static int in_range(Param *p, uint8_t *v) {
    if (p->kind != FC_RANGE)
        return 1;
    int32_t x = word32(v);
    return x >= (int32_t)word32(p->type + 2) && x <= (int32_t)word32(p->type + 6);
}

static unsigned encode(Frame *f, Stream *s, unsigned direction) {
    for (unsigned i = 0; i < f->count; ++i) {
        Param *p = &f->params[i];
        if (!(p->flags & direction))
            continue;
        const uint16_t *src = (const uint16_t *)f->args[p->slot];
        if (p->kind != FC_WSTRING && p->kind != FC_CARRAY) {
            unsigned n = width(p);
            void *v = scalar(f, p);
            uint8_t *dest = take(s, n == 8 ? 8 : 4, n, 1);
            if (!dest || !v || !in_range(p, v))
                return BAD_BOUND;
            bytes(dest, v, n);
            continue;
        }
        if (p->nullable) {
            uint8_t *referent = take(s, 4, 4, 1);
            if (!referent)
                return BAD_BOUND;
            put32(referent, src ? 0x20000 + i * 4 : 0);
            if (!src)
                continue;
        }
        unsigned cap = WXE_RPC_MAX_BYTES / 2, n;
        int array = p->kind == FC_CARRAY;
        int sized = array || p->type[1] == 0x44;
        if ((sized && !correlated(f, p, &cap)) || (!src && cap))
            return BAD_BOUND;
        if (direction == OUT && cap > p->maximum)
            return BAD_BOUND;
        if (array) {
            n = cap;
        } else {
            for (n = 0; n < cap && src[n]; ++n) {}
            if (n == cap)
                return BAD_BOUND;
            ++n;
        }
        uint8_t *header = take(s, 4, array ? 4 : 12, 1);
        uint8_t *data = take(s, 2, 2 * n, 1);
        if (!header || !data)
            return BAD_BOUND;
        put32(header, sized ? cap : n);
        if (!array) {
            put32(header + 4, 0);
            put32(header + 8, n);
        }
        bytes(data, src, n * 2);
    }
    return 0;
}

// Validate a complete request or response before dispatching or modifying
// caller memory. Correlation values can occur after the strings they size.
static unsigned decode(Frame *f, Stream *s, unsigned direction) {
    if ((!s->data && s->size) || s->size > WXE_RPC_MAX_BYTES)
        return BAD_STUB;
    for (unsigned i = 0; i < f->count; ++i) {
        Param *p = &f->params[i];
        if (!(p->flags & direction))
            continue;
        if (p->kind != FC_WSTRING && p->kind != FC_CARRAY) {
            unsigned n = width(p);
            uint8_t *src = take(s, n == 8 ? 8 : 4, n, 0);
            if (!src || !in_range(p, src))
                return BAD_STUB;
            p->payload = src;
            if (direction == IN && !(p->flags & SIMPLE_REF)) {
                f->args[p->slot] = 0;
                bytes(&f->args[p->slot], src, n);
            }
            continue;
        }
        if (p->nullable) {
            uint8_t *id = take(s, 4, 4, 0);
            if (!id)
                return BAD_STUB;
            if (!word32(id))
                continue;
        }
        int array = p->kind == FC_CARRAY;
        uint8_t *header = take(s, 4, array ? 4 : 12, 0);
        if (!header)
            return BAD_STUB;
        p->maximum = word32(header);
        p->actual = array ? p->maximum : word32(header + 8);
        if (p->maximum > WXE_RPC_MAX_BYTES / 2 || p->actual > p->maximum ||
            (!array && (word32(header + 4) || !p->actual)))
            return BAD_BOUND;
        p->payload = take(s, 2, 2 * p->actual, 0);
        if (!p->payload || (!array && word16(p->payload + 2 * (p->actual - 1))))
            return BAD_STUB;
    }
    if (s->pos != s->size)
        return BAD_STUB;
    unsigned reserved = 0;
    for (unsigned i = 0; i < f->count; ++i) {
        Param *p = &f->params[i];
        if (direction == OUT && !(p->flags & OUT))
            continue;
        int array = p->kind == FC_CARRAY;
        if (!array && p->kind != FC_WSTRING) {
            if (direction == OUT && !scalar(f, p))
                return BAD_STUB;
            continue;
        }
        if (array || p->type[1] == 0x44) {
            unsigned n;
            if (!correlated(f, p, &n) || ((p->flags & direction) && n != p->maximum))
                return BAD_BOUND;
            p->maximum = n;
        }
        if (p->maximum > (WXE_RPC_MAX_BYTES - reserved) / 2 ||
            (direction == OUT && p->maximum && !f->args[p->slot]))
            return BAD_BOUND;
        reserved += 2 * p->maximum;
    }
    for (unsigned i = 0; i < f->count; ++i) {
        Param *p = &f->params[i];
        int sequence = p->kind == FC_WSTRING || p->kind == FC_CARRAY;
        unsigned n = sequence ? 2 * p->actual : width(p);
        if (direction == OUT) {
            if (p->flags & OUT)
                bytes(sequence ? (void *)f->args[p->slot] : scalar(f, p), p->payload, n);
        } else if (p->nullable && !p->payload) {
            f->args[p->slot] = 0;
        } else if (sequence || (p->flags & SIMPLE_REF)) {
            unsigned capacity = sequence ? 2 * p->maximum : n;
            uint8_t *mem = wxe_rpc_alloc(capacity ? capacity : 1);
            if (!mem)
                return OUT_OF_MEMORY;
            p->storage = mem;
            f->args[p->slot] = (Word)mem;
            unsigned copied = p->flags & IN ? n : 0;
            bytes(mem, p->payload, copied);
            for (unsigned k = copied; k < capacity; ++k)
                mem[k] = 0;
        }
    }
    return 0;
}

static unsigned exchange(Frame *f, const WxeRpcSyntax *iid) {
    for (unsigned i = 0; i < f->count; ++i) {
        Param *p = &f->params[i];
        if ((p->flags & SIMPLE_REF) && !f->args[p->slot])
            return 1780; // RPC_X_NULL_REF_POINTER
    }
    Stream request = {wxe_rpc_alloc(WXE_RPC_MAX_BYTES), WXE_RPC_MAX_BYTES, 0};
    if (!request.data)
        return OUT_OF_MEMORY;
    unsigned error = encode(f, &request, IN);
    void *result = NULL;
    unsigned len = 0;
    if (!error)
        error = wxe_rpc_call(f->args[0], iid, f->proc, request.data, request.pos, &result, &len);
    wxe_rpc_free(request.data);
    if (!error) {
        Stream reply = {result, len, 0};
        error = decode(f, &reply, OUT);
    }
    wxe_rpc_free(result);
    return error;
}

extern void __stdcall RaiseException(unsigned, unsigned, unsigned, const Word *);

#ifndef _M_IX86
// PE32 needs a marked raise site for its explicit stubs, see ndr_explicit.c.
__declspec(dllexport) void RpcRaiseException(uint32_t status) { RaiseException(status, 1, 0, NULL); }
#endif

__declspec(dllexport) Word __cdecl NdrClientCall2(const Stub *stub, const uint8_t *fmt, ...) {
    Frame f;
    unsigned error = describe(&f, stub, fmt);
    if (!error) {
        va_list ap;
        va_start(ap, fmt);
#ifdef _M_IX86
        const Word *stack = va_arg(ap, const Word *);
        if (!stack)
            error = BAD_STUB;
        else
            bytes(f.args, stack, sizeof(Word) * (f.words - 1));
#else
        for (unsigned i = 0; i < f.words - 1; ++i)
            f.args[i] = va_arg(ap, Word);
#endif
        va_end(ap);
        f.args[f.words - 1] = 0;
        if (!error)
            error = exchange(&f, &stub->spec->InterfaceId);
    }
    if (error) {
        RaiseException(error, 1, 0, NULL);
        return error;
    }
    return f.args[f.words - 1];
}

// Use the exact stack width of the registered manager routine. On i386
// the callee pops its arguments. The last MIDL slot holds the return value.
static unsigned invoke(Word target, Word *a, unsigned count) {
#define SIGNATURE_1 Word
#define ARGUMENTS_1 a[0]
#define CALL(N) case N: return ((unsigned (__stdcall *)(SIGNATURE_##N))target)(ARGUMENTS_##N)
    switch (count) {
        CALL(1);
#define SIGNATURE_2 SIGNATURE_1, Word
#define ARGUMENTS_2 ARGUMENTS_1, a[1]
        CALL(2);
#define SIGNATURE_3 SIGNATURE_2, Word
#define ARGUMENTS_3 ARGUMENTS_2, a[2]
        CALL(3);
#define SIGNATURE_4 SIGNATURE_3, Word
#define ARGUMENTS_4 ARGUMENTS_3, a[3]
        CALL(4);
#define SIGNATURE_5 SIGNATURE_4, Word
#define ARGUMENTS_5 ARGUMENTS_4, a[4]
        CALL(5);
#define SIGNATURE_6 SIGNATURE_5, Word
#define ARGUMENTS_6 ARGUMENTS_5, a[5]
        CALL(6);
#define SIGNATURE_7 SIGNATURE_6, Word
#define ARGUMENTS_7 ARGUMENTS_6, a[6]
        CALL(7);
#define SIGNATURE_8 SIGNATURE_7, Word
#define ARGUMENTS_8 ARGUMENTS_7, a[7]
        CALL(8);
#define SIGNATURE_9 SIGNATURE_8, Word
#define ARGUMENTS_9 ARGUMENTS_8, a[8]
        CALL(9);
#define SIGNATURE_10 SIGNATURE_9, Word
#define ARGUMENTS_10 ARGUMENTS_9, a[9]
        CALL(10);
#define SIGNATURE_11 SIGNATURE_10, Word
#define ARGUMENTS_11 ARGUMENTS_10, a[10]
        CALL(11);
#define SIGNATURE_12 SIGNATURE_11, Word
#define ARGUMENTS_12 ARGUMENTS_11, a[11]
        CALL(12);
#define SIGNATURE_13 SIGNATURE_12, Word
#define ARGUMENTS_13 ARGUMENTS_12, a[12]
        CALL(13);
#define SIGNATURE_14 SIGNATURE_13, Word
#define ARGUMENTS_14 ARGUMENTS_13, a[13]
        CALL(14);
#define SIGNATURE_15 SIGNATURE_14, Word
#define ARGUMENTS_15 ARGUMENTS_14, a[14]
        CALL(15);
#define SIGNATURE_16 SIGNATURE_15, Word
#define ARGUMENTS_16 ARGUMENTS_15, a[15]
        CALL(16);
#define SIGNATURE_17 SIGNATURE_16, Word
#define ARGUMENTS_17 ARGUMENTS_16, a[16]
        CALL(17);
#define SIGNATURE_18 SIGNATURE_17, Word
#define ARGUMENTS_18 ARGUMENTS_17, a[17]
        CALL(18);
#define SIGNATURE_19 SIGNATURE_18, Word
#define ARGUMENTS_19 ARGUMENTS_18, a[18]
        CALL(19);
#define SIGNATURE_20 SIGNATURE_19, Word
#define ARGUMENTS_20 ARGUMENTS_19, a[19]
        CALL(20);
#define SIGNATURE_21 SIGNATURE_20, Word
#define ARGUMENTS_21 ARGUMENTS_20, a[20]
        CALL(21);
#define SIGNATURE_22 SIGNATURE_21, Word
#define ARGUMENTS_22 ARGUMENTS_21, a[21]
        CALL(22);
#define SIGNATURE_23 SIGNATURE_22, Word
#define ARGUMENTS_23 ARGUMENTS_22, a[22]
        CALL(23);
    }
    return BAD_STUB;
}

static unsigned dispatch(RPC_MESSAGE *m, const RPC_SERVER_INTERFACE *spec) {
    if (!spec || !spec->InterpreterInfo || !spec->DispatchTable ||
        m->ProcNum >= spec->DispatchTable->DispatchTableCount || m->DataRepresentation != 0x10)
        return BAD_STUB;
    const Interpreter *info = spec->InterpreterInfo;
    if (!info->stub || !info->managers || !info->procedures || !info->offsets ||
        !info->managers[m->ProcNum] || info->offsets[m->ProcNum] == 0xffff || info->thunks)
        return UNSUPPORTED_TYPE;
    Frame f;
    unsigned error = describe(&f, info->stub, info->procedures + info->offsets[m->ProcNum]);
    if (error || f.proc != m->ProcNum)
        return error ? error : BAD_STUB;
    f.args[0] = m->Handle;
    Stream request = {m->Buffer, m->BufferLength, 0};
    error = decode(&f, &request, IN);
    if (!error) {
        f.args[f.words - 1] = invoke(info->managers[f.proc], f.args, f.words - 1);
        m->BufferLength = WXE_RPC_MAX_BYTES;
        error = I_RpcGetBuffer(m);
        if (!error) {
            Stream reply = {m->Buffer, m->BufferLength, 0};
            error = encode(&f, &reply, OUT);
            m->BufferLength = reply.pos;
        }
    }
    for (unsigned i = 0; i < f.count; ++i)
        if (f.params[i].storage)
            wxe_rpc_free(f.params[i].storage);
    return error;
}

void WIN(NdrServerCall2, 4) NdrServerCall2(RPC_MESSAGE *m) {
    if (m) {
        unsigned error = dispatch(m, m->RpcInterfaceInformation);
        if (error)
            wxe_rpc_fault(m, error);
    }
}
