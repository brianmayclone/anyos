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
    int bounds;
    uint32_t version;
    const void *failure;
    long midl;
    const void *faults, *users;
} Stub;
typedef struct {
    const Stub *stub;
    const Word *managers;
    const uint8_t *procedures;
    const uint16_t *offsets;
    const void *thunks;
} Interpreter;

enum { BAD_STUB = 1783, UNSUPPORTED_TYPE = 1732, OUT_OF_MEMORY = 14, BAD_BOUND = 1734,
       NULL_REFERENCE = 1780 };

#include <stdarg.h>
#include "user_marshal.h"
#include "ndr_object.h"

enum {
    MUST_SIZE = 1, MUST_FREE = 2, IN = 8, OUT = 16, RETVAL = 32, BASE = 64, BY_VALUE = 128, SIMPLE_REF = 256,
    FLAGS = MUST_SIZE | MUST_FREE | IN | OUT | RETVAL | BASE | BY_VALUE | SIMPLE_REF,
    STACK_SIZE = 0xe000, // the server's stack allocation, only a hint
    MAX_PARAMS = 20, MAX_WORDS = 24
};

typedef struct {
    unsigned flags, slot;
    const uint8_t *type;
    uint8_t *data; // received value of an output, until all of them are valid
    unsigned bytes;
} Param;
typedef struct {
    Word args[MAX_WORDS];
    Param params[MAX_PARAMS];
    unsigned count, words, proc;
    int object; // a COM method: its first word is the interface pointer
    Ndr ndr;
} Frame;

// Compiled MIDL metadata belongs to the local module. The peer sends only
// NDR data. It cannot provide a routine address, argument offset or pointer.
static unsigned describe(Frame *f, const Stub *stub, const uint8_t *fmt) {
    // Oi2 with an extension header. A remote procedure takes an explicit
    // primitive binding at stack offset 0, a COM method its own object.
    if (!stub || !fmt)
        return UNSUPPORTED_TYPE;
    f->object = fmt[0] == 0x33 && (fmt[1] & ~0x21) == 0x4c;
    const uint8_t *head = fmt + (f->object ? 14 : 18);
    if ((!f->object && (!stub->spec || fmt[0] || (fmt[1] & ~1) != 0x48 || word32(fmt + 10) != 0x32)) ||
        !(head[0] & 0x40) || (head[2] != 8 && head[2] != 10))
        return UNSUPPORTED_TYPE;
    f->proc = word16(fmt + 6);
    f->count = head[1];
    f->words = word16(fmt + 8) / sizeof(Word);
    if (!f->count || f->count > MAX_PARAMS || f->words < 2 || f->words > MAX_WORDS ||
        word16(fmt + 8) % sizeof(Word))
        return BAD_STUB;
    Ndr *c = &f->ndr;
    *c = (Ndr){.stack = f->args, .stack_bytes = f->words * sizeof(Word), .correlation = head[3] & 1 ? 6 : 4,
               .allocate = stub->allocate, .release = stub->release,
               .users = f->object ? stub->users : NULL, .com = f->object};
    unsigned next = 1;
    const uint8_t *d = head + 2 + head[2];
    for (unsigned i = 0; i < f->count; ++i, d += 6) {
        Param *p = &f->params[i];
        p->flags = word16(d);
        p->slot = next++;
        p->data = NULL;
        p->bytes = 0;
        if (word16(d + 2) != p->slot * sizeof(Word) ||
            !!(p->flags & RETVAL) != (i + 1 == f->count))
            return BAD_STUB;
        if ((p->flags & ~(FLAGS | STACK_SIZE)) || !(p->flags & (IN | OUT)))
            return UNSUPPORTED_TYPE;
        if (p->flags & BASE) {
            // The low byte of the parameter is the type itself.
            p->type = d + 4;
            unsigned size = base_memory(*p->type);
            if (!size || (p->flags & BY_VALUE) || (!(p->flags & (SIMPLE_REF | RETVAL)) && (p->flags & OUT)) ||
                ((p->flags & RETVAL) && ((p->flags & (IN | SIMPLE_REF)) || size > 4)))
                return UNSUPPORTED_TYPE;
            if (size > sizeof(Word) && !(p->flags & SIMPLE_REF))
                ++next;
            continue;
        }
        if (!stub->types)
            return BAD_STUB;
        p->type = stub->types + word16(d + 4);
        if (!known(c, p->type, 0) || (p->flags & RETVAL) ||
            ((p->flags & BY_VALUE) &&
             ((p->type[0] != T_RANGE && p->type[0] != T_USER) || (p->flags & (OUT | SIMPLE_REF)))))
            return UNSUPPORTED_TYPE;
        if (p->flags & BY_VALUE)
            next += (memory_size(c, p->type) - 1) / sizeof(Word);
        if (!(p->flags & OUT))
            continue;
        const uint8_t *t = p->type;
        int slot = !(p->flags & SIMPLE_REF) && is_pointer(t[0]);
        if ((slot && t[0] != T_RP) || (t[0] == T_IP && !(p->flags & SIMPLE_REF)))
            return UNSUPPORTED_TYPE;
        if (slot)
            t = pointee(t);
        // An unsized string output has no known capacity. Pointers inside
        // an object that travels both ways would need their old memory.
        if ((is_string(t[0]) && t[1] != T_SIZED) ||
            (!is_user(t[0]) && (p->flags & IN) && holds_user(c, t)) ||
            (!is_user(t[0]) && holds_pointers(c, t) && ((p->flags & IN) || !c->allocate || !c->release)))
            return UNSUPPORTED_TYPE;
    }
    return next == f->words ? 0 : BAD_STUB;
}

// A parameter is a value in its slot, a pointer that the format describes,
// or an address that the format leaves out.
static int in_slot(const Param *p) {
    return (p->flags & BY_VALUE) || ((p->flags & BASE) && !(p->flags & SIMPLE_REF)) ||
           (!(p->flags & (BASE | SIMPLE_REF)) && (is_pointer(p->type[0]) || p->type[0] == T_IP));
}

static unsigned encode(Frame *f, Stream *s, unsigned direction, Mode mode) {
    f->ndr.stream = s;
    f->ndr.depth = 0;
    for (unsigned i = 0; i < f->count; ++i) {
        Param *p = &f->params[i];
        if (!(p->flags & direction))
            continue;
        uint8_t *memory = in_slot(p) ? (uint8_t *)&f->args[p->slot] : (uint8_t *)f->args[p->slot];
        unsigned n = 1;
        if (!memory) {
            // Only an array without elements needs no memory.
            if (p->type[0] != T_CARRAY || !correlated(&f->ndr, p->type + 4, &n) || n)
                return BAD_BOUND;
        }
        unsigned error = write_object(&f->ndr, p->type, memory, mode);
        if (error)
            return error;
    }
    return 0;
}

// Read a complete request or response, then check it against the local
// correlations. Counts can come after the arrays that they size.
static unsigned decode(Frame *f, Stream *s, unsigned direction) {
    Ndr *c = &f->ndr;
    if ((!s->data && s->size) || s->size > WXE_RPC_MAX_BYTES)
        return BAD_STUB;
    c->stream = s;
    c->depth = 0;
    c->request = direction == IN;
    Word caller[MAX_WORDS];
    bytes(caller, f->args, sizeof caller);
    unsigned error = 0;
    for (unsigned i = 0; i < f->count && !error; ++i) {
        Param *p = &f->params[i];
        if (!(p->flags & direction))
            continue;
        const uint8_t *t = p->type;
        int slot = in_slot(p);
        if (direction == OUT && t[0] == T_RP && slot) {
            // The caller's pointer itself is no output, its pointee is.
            t = pointee(t);
            slot = 0;
        }
        c->local = 1;
        error = read_referent(c, t, &p->data);
        p->bytes = c->bytes;
        if (error)
            break;
        if (slot) {
            f->args[p->slot] = 0;
            bytes(&f->args[p->slot], p->data, p->bytes);
        } else {
            f->args[p->slot] = (Word)p->data;
        }
    }
    if (!error && s->pos != s->size)
        error = BAD_STUB;
    if (!error) {
        s->pos = 0;
        error = encode(f, s, direction, VERIFY);
    }
    for (unsigned pass = 0; direction == OUT && pass < 2; ++pass)
        for (unsigned i = 0; i < f->count; ++i) {
            Param *p = &f->params[i];
            if (!(p->flags & OUT) || (p->flags & RETVAL))
                continue;
            void *to = (void *)caller[p->slot];
            if (!pass)
                error = error ? error : p->bytes && !to ? BAD_STUB : 0;
            else if (!error) {
                // The new value replaces the one that the caller passed in.
                const uint8_t *t = in_slot(p) ? pointee(p->type) : p->type;
                if ((p->flags & IN) && is_user(t[0]))
                    user_release(c, t, to);
                bytes(to, p->data, p->bytes);
            }
        }
    return error;
}

// The manager gets zeroed memory for each output that is no input too.
static unsigned provide(Frame *f) {
    Ndr *c = &f->ndr;
    for (unsigned pass = 0; pass < 2; ++pass)
        for (unsigned i = 0; i < f->count; ++i) {
            Param *p = &f->params[i];
            const uint8_t *t = p->type;
            if ((p->flags & (IN | OUT | RETVAL)) != OUT)
                continue;
            if (in_slot(p)) {
                if (t[0] != T_RP)
                    return UNSUPPORTED_TYPE;
                t = pointee(t);
            }
            // Single objects first, since counts can be among them.
            int counted = is_string(t[0]) || conformant(t);
            if (counted != (int)pass)
                continue;
            unsigned n = 1, size = is_string(t[0]) ? (t[0] == T_WSTRING ? 2 : 1) :
                                   t[0] == T_CARRAY ? word16(t + 2) :
                                   counted ? memory_size(c, array_element(c, t)) : memory_size(c, t);
            if (counted && ((is_string(t[0]) && t[1] != T_SIZED) ||
                            !correlated(c, t + (is_string(t[0]) ? 2 : 4), &n) || n > MAX_MEMORY / size))
                return BAD_BOUND;
            c->local = 1;
            uint8_t *memory = reserve(c, n * size);
            if (!memory)
                return OUT_OF_MEMORY;
            f->args[p->slot] = (Word)memory;
        }
    return 0;
}

static unsigned exchange(Frame *f, const WxeRpcSyntax *iid) {
    for (unsigned i = 0; i < f->count; ++i) {
        Param *p = &f->params[i];
        if (((p->flags & SIMPLE_REF) || (!(p->flags & BASE) && p->type[0] == T_RP)) && !f->args[p->slot])
            return NULL_REFERENCE;
    }
    Stream request = {wxe_rpc_alloc(WXE_RPC_MAX_BYTES), WXE_RPC_MAX_BYTES, 0};
    if (!request.data)
        return OUT_OF_MEMORY;
    unsigned error = encode(f, &request, IN, WRITE);
    void *result = NULL;
    unsigned len = 0;
    if (!error)
        error = wxe_rpc_call(f->args[0], iid, f->proc, request.data, request.pos, &result, &len);
    wxe_rpc_free(request.data);
    if (!error) {
        Stream reply = {result, len, 0};
        error = decode(f, &reply, OUT);
        discard(&f->ndr, error != 0);
    }
    wxe_rpc_free(result);
    return error;
}

extern void __stdcall RaiseException(unsigned, unsigned, unsigned, const Word *);

#ifndef _M_IX86
// PE32 needs a marked raise site for its explicit stubs, see ndr_explicit.c.
__declspec(dllexport) void RpcRaiseException(uint32_t status) { RaiseException(status, 1, 0, NULL); }
#endif

static uint32_t com_exchange(Frame *f);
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
            error = f.object ? 0 : exchange(&f, &stub->spec->InterfaceId);
        if (!error && f.object)
            return com_exchange(&f);
    }
    if (error) {
        RaiseException(error, 1, 0, NULL);
        return error;
    }
    return f.args[f.words - 1];
}

// Use the exact stack width of the registered manager routine. On i386
// the callee pops its arguments. The last MIDL slot holds the return value.
#ifndef _M_IX86
unsigned wxe_ndr_invoke(Word target, const Word *args, unsigned count);
#define invoke wxe_ndr_invoke
#else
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
#endif

// Outputs the manager allocated. Arguments and their memory follow.
static void release_outputs(Frame *f) {
    for (unsigned i = 0; i < f->count; ++i) {
        Param *p = &f->params[i];
        if ((p->flags & BASE) || !(p->flags & OUT))
            continue;
        const uint8_t *t = in_slot(p) ? pointee(p->type) : p->type;
        if (!holds_pointers(&f->ndr, t) && !holds_user(&f->ndr, t))
            continue;
        if (p->flags & IN) // discard() frees what came with the request
            continue;
        f->ndr.depth = 0;
        write_fixed(&f->ndr, t, (uint8_t *)f->args[p->slot], RELEASE);
        write_deferred(&f->ndr, t, (uint8_t *)f->args[p->slot], RELEASE);
    }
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
    if (error || f.object || f.proc != m->ProcNum)
        return error ? error : BAD_STUB;
    f.args[0] = m->Handle;
    Stream request = {m->Buffer, m->BufferLength, 0};
    error = decode(&f, &request, IN);
    if (!error)
        error = provide(&f);
    if (!error) {
        f.args[f.words - 1] = invoke(info->managers[f.proc], f.args, f.words - 1);
        m->BufferLength = WXE_RPC_MAX_BYTES;
        error = I_RpcGetBuffer(m);
        if (!error) {
            Stream reply = {m->Buffer, m->BufferLength, 0};
            error = encode(&f, &reply, OUT, WRITE);
            m->BufferLength = reply.pos;
        }
        release_outputs(&f);
    }
    discard(&f.ndr, 1);
    return error;
}

void WIN(NdrServerCall2, 4) NdrServerCall2(RPC_MESSAGE *m) {
    if (m) {
        unsigned error = dispatch(m, m->RpcInterfaceInformation);
        if (error)
            wxe_rpc_fault(m, error);
    }
}

#include "ndr_com.h"
