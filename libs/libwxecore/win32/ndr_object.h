// SPDX-License-Identifier: MIT
// NDR32 objects described by MIDL type format strings: base types, strings,
// structures, arrays and the pointers between them. The descriptions belong
// to the local module. The peer supplies only the data.
//
// An object travels in two passes. The first holds its fixed part, with a
// referent marker for each embedded pointer, the second the pointees in the
// same order. Interface pointers travel as references of the COM runtime. Full pointers are treated as unique ones, without aliases.
#pragma once

enum {
    T_BYTE = 1, T_CHAR, T_SMALL, T_USMALL, T_WCHAR, T_SHORT, T_USHORT, T_LONG, T_ULONG,
    T_FLOAT, T_HYPER, T_DOUBLE, T_ENUM16, T_ENUM32, T_ERROR = 0x10, T_IP = 0x2f, T_CONSTANT_IID = 0x5a,
    T_RP = 0x11, T_UP, T_OP, T_FP,
    T_STRUCT = 0x15, T_BOGUS_STRUCT = 0x1a, T_CARRAY = 0x1b, T_SMFARRAY = 0x1d, T_LGFARRAY = 0x1e,
    T_BOGUS_ARRAY = 0x21, T_CSTRING = 0x22, T_WSTRING = 0x25,
    T_POINTER = 0x36, T_ALIGN2, T_ALIGN4, T_ALIGN8, T_PAD1 = 0x3d, T_PAD7 = 0x43,
    T_SIZED = 0x44, T_POINTERS = 0x4b, T_EMBEDDED = 0x4c, T_DEREF = 0x54, T_DIV2, T_MULT2, T_ADD1,
    T_SUB1, T_END = 0x5b, T_PAD = 0x5c, T_USER = 0xb4, T_RANGE = 0xb7, T_INT3264, T_UINT3264,
    P_SIMPLE = 8, MAX_DEPTH = 16, MAX_MEMORY = 4 * WXE_RPC_MAX_BYTES
};

typedef struct {
    uint8_t *data;
    unsigned size, pos;
} Stream;

// WRITE marshals. VERIFY walks received memory again and compares the counts
// of the stream with their local correlations. RELEASE frees the pointees.
typedef enum { WRITE, VERIFY, RELEASE } Mode;
typedef struct Block {
    struct Block *next;
    void *memory;
    int local; // from the transport instead of the stub's allocator
    const uint8_t *user; // or a value of this type, which its own routine frees
    unsigned from, to;   // and where it was in the stream
} Block;
// The routines of a [wire_marshal] or [user_marshal] type, such as BSTR
typedef struct {
    uint32_t (__stdcall *size)(uint32_t *flags, uint32_t start, void *);
    uint8_t *(__stdcall *marshal)(uint32_t *flags, uint8_t *, void *);
    uint8_t *(__stdcall *unmarshal)(uint32_t *flags, uint8_t *, void *);
    void (__stdcall *release)(uint32_t *flags, void *);
} UserRoutines;
typedef struct { // USER_MARSHAL_CB
    uint32_t flags;
    void *message, *reserved;
    uint32_t signature, kind;
    const uint8_t *format, *type;
} UserCall;
typedef struct {
    Stream *stream;
    Word *stack;           // the arguments, for top level correlations
    unsigned stack_bytes;
    unsigned correlation;  // size of a correlation descriptor
    const uint8_t *memory; // innermost structure, for member correlations
    void *(__stdcall *allocate)(size_t);
    void (__stdcall *release)(void *);
    Block *blocks;
    unsigned total, depth, referents;
    unsigned bytes; // initialised bytes of the object read last
    int local;      // the next allocation belongs to the interpreter
    int request;    // and here all of them do
    const UserRoutines *users;
    int com;        // interface pointers can occur
} Ndr;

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
static uint8_t *load(const void *slot) {
    uint8_t *p;
    bytes(&p, slot, sizeof p);
    return p;
}
static void store(void *slot, const void *p) { bytes(slot, &p, sizeof p); }

// Reserve n aligned bytes. Only a marshalling pass clears the padding.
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

static const uint8_t *relative(const uint8_t *p) { return p + (int16_t)word16(p); }
// Objects of the COM runtime, see remote.h. The results are HRESULTs.
uint32_t wxe_com_pack(void *object, const void *iid, uint8_t *data);
uint32_t wxe_com_unpack(const uint8_t *data, void **object);
static int is_user(unsigned kind) { return kind == T_USER || kind == T_IP; } // with routines of its own
static int is_pointer(unsigned kind) { return kind >= T_RP && kind <= T_FP; }
static int is_string(unsigned kind) { return kind == T_CSTRING || kind == T_WSTRING; }
static const uint8_t *pointee(const uint8_t *t) { return t[1] & P_SIMPLE ? t + 2 : relative(t + 2); }

static unsigned base_memory(unsigned kind) {
    switch (kind) {
    case T_BYTE: case T_CHAR: case T_SMALL: case T_USMALL: return 1;
    case T_WCHAR: case T_SHORT: case T_USHORT: return 2;
    case T_LONG: case T_ULONG: case T_FLOAT: case T_ENUM16: case T_ENUM32: case T_ERROR: return 4;
    case T_HYPER: case T_DOUBLE: return 8;
    case T_INT3264: case T_UINT3264: return sizeof(Word);
    }
    return 0;
}
static unsigned base_wire(unsigned kind) {
    if (kind == T_ENUM16)
        return 2;
    return kind == T_INT3264 || kind == T_UINT3264 ? 4 : base_memory(kind);
}

static const uint8_t *array_element(const Ndr *c, const uint8_t *t) {
    const uint8_t *e = t[0] == T_SMFARRAY ? t + 4 : t[0] == T_LGFARRAY ? t + 6 :
                       t + 4 + c->correlation * (t[0] == T_BOGUS_ARRAY ? 2 : 1);
    return e[0] == T_EMBEDDED ? relative(e + 2) : e;
}
static unsigned memory_size(const Ndr *c, const uint8_t *t) {
    if (is_pointer(t[0]) || t[0] == T_IP)
        return sizeof(void *);
    switch (t[0]) {
    case T_STRUCT: case T_BOGUS_STRUCT: case T_SMFARRAY: return word16(t + 2);
    case T_LGFARRAY: return word32(t + 2);
    case T_RANGE: return base_memory(t[1] & 15);
    case T_USER: return word16(t + 4);
    case T_BOGUS_ARRAY: return word16(t + 2) * memory_size(c, array_element(c, t));
    }
    return base_memory(t[0]);
}

static int conformant(const uint8_t *t) {
    return t[0] == T_CARRAY || (t[0] == T_BOGUS_ARRAY && word32(t + 4) != ~0u);
}
static int correlation_known(const uint8_t *p) {
    unsigned kind = p[0] & 0xf0;
    if (kind == 0x40)
        return 1; // a constant
    return (kind == 0x10 || kind == 0x20) && base_memory(p[0] & 15) &&
           (!p[1] || (p[1] >= T_DEREF && p[1] <= T_SUB1));
}

// Everything the passes below can walk. A nesting limit also ends the
// description of a recursive type.
static int known(const Ndr *c, const uint8_t *t, unsigned depth) {
    if (depth > MAX_DEPTH)
        return 0;
    if (is_pointer(t[0]))
        return known(c, pointee(t), depth + 1);
    if (base_memory(t[0]))
        return 1;
    switch (t[0]) {
    case T_CSTRING: case T_WSTRING:
        return t[1] == T_PAD || (t[1] == T_SIZED && correlation_known(t + 2));
    case T_USER: // inline, or behind the marker of a unique pointer
        return c->users && !(t[1] & 0x70) && (t[1] & 15) < 8 && word16(t + 4);
    case T_IP:
        // Its IID is part of the type, or a pointer to it is another
        // parameter or member, which can also give the address of one.
        return c->com && (t[1] == T_CONSTANT_IID ||
                          (t[1] == T_PAD && ((t[2] & 0xf0) == 0x10 || (t[2] & 0xf0) == 0x20) &&
                           (!t[3] || t[3] == T_DEREF)));
    case T_RANGE:
        return base_memory(t[1] & 15) && base_memory(t[1] & 15) <= 4;
    case T_STRUCT:
        return t[1] < 8 && word16(t + 2);
    case T_CARRAY:
        // Its elements have the same layout in memory. A pointer layout,
        // which only 32-bit stubs use, is not supported.
        return t[1] < 8 && word16(t + 2) && correlation_known(t + 4) && t[4 + c->correlation] != T_POINTERS;
    case T_SMFARRAY:
        return t[1] < 8 && t[4] != T_POINTERS;
    case T_LGFARRAY:
        return t[1] < 8 && t[6] != T_POINTERS;
    case T_BOGUS_ARRAY: {
        const uint8_t *e = array_element(c, t);
        return t[1] < 8 && (word32(t + 4) == ~0u || correlation_known(t + 4)) &&
               word32(t + 4 + c->correlation) == ~0u && !is_string(e[0]) && !conformant(e) &&
               known(c, e, depth + 1) && memory_size(c, e);
    }
    case T_BOGUS_STRUCT: {
        if (t[1] > 7 || word16(t + 4))
            return 0; // a conformant array at its end
        const uint8_t *pointers = word16(t + 6) ? relative(t + 6) : NULL;
        unsigned at = 0;
        for (const uint8_t *m = t + 8; *m != T_END; ++m) {
            unsigned n = base_memory(*m);
            if (*m == T_POINTER) {
                if (!pointers || !is_pointer(pointers[0]) || !known(c, pointers, depth + 1))
                    return 0;
                pointers += 4;
                n = sizeof(void *);
            } else if (*m == T_EMBEDDED) {
                const uint8_t *e = relative(m + 2);
                if (is_string(e[0]) || is_pointer(e[0]) || conformant(e) || !known(c, e, depth + 1))
                    return 0;
                n = m[1] + memory_size(c, e);
                m += 3;
            } else if (*m >= T_ALIGN2 && *m <= T_ALIGN8) {
                unsigned align = 2u << (*m - T_ALIGN2);
                at = (at + align - 1) & ~(align - 1);
            } else if (*m >= T_PAD1 && *m <= T_PAD7) {
                n = *m - T_PAD1 + 1;
            } else if (!n && *m != T_PAD) {
                return 0;
            }
            at += n;
        }
        return at <= word16(t + 2);
    }
    }
    return 0;
}
static int holds_user(const Ndr *c, const uint8_t *t) {
    if (is_user(t[0]))
        return 1;
    if (is_pointer(t[0]))
        return holds_user(c, pointee(t));
    if (t[0] == T_BOGUS_ARRAY)
        return holds_user(c, array_element(c, t));
    if (t[0] == T_BOGUS_STRUCT) {
        const uint8_t *pointers = relative(t + 6);
        for (const uint8_t *m = t + 8; *m != T_END; ++m) {
            if (*m == T_POINTER) {
                if (holds_user(c, pointers))
                    return 1;
                pointers += 4;
            } else if (*m == T_EMBEDDED) {
                if (holds_user(c, relative(m + 2)))
                    return 1;
                m += 3;
            }
        }
    }
    return 0;
}
// A second pass follows for the type.
static int holds_pointers(const Ndr *c, const uint8_t *t) {
    if (is_pointer(t[0]) || t[0] == T_IP || (t[0] == T_USER && t[1] & 0x80))
        return 1;
    if (t[0] == T_BOGUS_ARRAY)
        return holds_pointers(c, array_element(c, t));
    if (t[0] == T_BOGUS_STRUCT)
        for (const uint8_t *m = t + 8; *m != T_END; ++m) {
            if (*m == T_POINTER || (*m == T_EMBEDDED && holds_pointers(c, relative(m + 2))))
                return 1;
            if (*m == T_EMBEDDED)
                m += 3;
        }
    return 0;
}

// The element count that a local variable gives for an array or a string.
static int correlated(const Ndr *c, const uint8_t *p, unsigned *n) {
    int64_t value = 0;
    if ((p[0] & 0xf0) == 0x40) {
        *n = (unsigned)p[1] << 16 | word16(p + 2);
        return *n <= WXE_RPC_MAX_BYTES;
    }
    int top = (p[0] & 0xf0) == 0x20;
    const uint8_t *from = top ? (const uint8_t *)c->stack : c->memory;
    unsigned offset = word16(p + 2);
    if (!from || (top && (offset % sizeof(Word) || offset >= c->stack_bytes)))
        return 0;
    from += offset;
    if (p[1] == T_DEREF && !(from = load(from)))
        return 0;
    switch (p[0] & 15) {
    case T_BYTE: case T_USMALL: case T_CHAR: value = from[0]; break;
    case T_SMALL: value = (int8_t)from[0]; break;
    case T_SHORT: value = (int16_t)word16(from); break;
    case T_WCHAR: case T_USHORT: value = word16(from); break;
    case T_LONG: value = (int32_t)word32(from); break;
    case T_HYPER: bytes(&value, from, 8); break;
    default: value = word32(from); break;
    }
    switch (p[1]) {
    case T_DIV2: value /= 2; break;
    case T_MULT2: value *= 2; break;
    case T_ADD1: ++value; break;
    case T_SUB1: --value; break;
    }
    *n = (unsigned)value;
    return value >= 0 && value <= WXE_RPC_MAX_BYTES;
}

static int in_range(const uint8_t *t, const uint8_t *v) {
    unsigned kind = t[1] & 15;
    int32_t x = kind == T_SMALL ? (int8_t)v[0] : base_memory(kind) == 1 ? v[0] :
                kind == T_SHORT ? (int16_t)word16(v) : base_memory(kind) == 2 ? (int32_t)word16(v) :
                (int32_t)word32(v);
    if (kind == T_ULONG)
        return (uint32_t)x >= word32(t + 2) && (uint32_t)x <= word32(t + 6);
    return x >= (int32_t)word32(t + 2) && x <= (int32_t)word32(t + 6);
}

// Visit the members of a structure that the passes treat separately.
typedef unsigned (*Visit)(Ndr *, const uint8_t *type, uint8_t *memory, Mode);
static unsigned members(Ndr *c, const uint8_t *t, uint8_t *memory, Mode mode, Visit visit) {
    const uint8_t *pointers = relative(t + 6), *outer = c->memory;
    unsigned at = 0, error = 0;
    c->memory = memory;
    for (const uint8_t *m = t + 8; !error && *m != T_END; ++m) {
        if (*m == T_POINTER) {
            error = visit(c, pointers, memory + at, mode);
            pointers += 4;
            at += sizeof(void *);
        } else if (*m == T_EMBEDDED) {
            const uint8_t *e = relative(m + 2);
            at += m[1];
            error = visit(c, e, memory + at, mode);
            at += memory_size(c, e);
            m += 3;
        } else if (*m >= T_ALIGN2 && *m <= T_ALIGN8) {
            unsigned align = 2u << (*m - T_ALIGN2);
            at = (at + align - 1) & ~(align - 1);
        } else if (*m >= T_PAD1 && *m <= T_PAD7) {
            at += *m - T_PAD1 + 1;
        } else if (*m != T_PAD) {
            error = visit(c, m, memory + at, mode);
            at += base_memory(*m);
        }
    }
    c->memory = outer;
    return error;
}
static unsigned elements(Ndr *c, const uint8_t *t, uint8_t *memory, unsigned n, Mode mode, Visit visit) {
    const uint8_t *e = array_element(c, t);
    unsigned size = memory_size(c, e), error = 0;
    for (unsigned i = 0; i < n && !error; ++i)
        error = visit(c, e, memory + i * size, mode);
    return error;
}

static unsigned write_count(Ndr *c, unsigned n, Mode mode) {
    if (mode == RELEASE)
        return 0;
    uint8_t *p = take(c->stream, 4, 4, mode == WRITE);
    if (!p)
        return BAD_BOUND;
    if (mode == WRITE)
        put32(p, n);
    return word32(p) == n ? 0 : BAD_BOUND;
}
static unsigned write_block(Ndr *c, unsigned align, const void *memory, unsigned n, Mode mode) {
    if (mode == RELEASE)
        return 0;
    uint8_t *p = take(c->stream, align, n, mode == WRITE);
    if (!p)
        return BAD_BOUND;
    if (mode == WRITE)
        bytes(p, memory, n);
    return 0;
}
static unsigned write_string(Ndr *c, const uint8_t *t, const uint8_t *text, Mode mode) {
    unsigned width = t[0] == T_WSTRING ? 2 : 1, cap = WXE_RPC_MAX_BYTES / width, n = 0;
    if (mode == RELEASE)
        return 0;
    if (t[1] == T_SIZED && !correlated(c, t + 2, &cap))
        return BAD_BOUND;
    while (n < cap && (text[n * width] || (width == 2 && text[n * 2 + 1])))
        ++n;
    if (n++ >= cap)
        return BAD_BOUND;
    unsigned error = write_count(c, t[1] == T_SIZED ? cap : n, mode);
    if (!error && !(error = write_count(c, 0, mode)) && !(error = write_count(c, n, mode)))
        error = write_block(c, width, text, n * width, mode);
    return error;
}

static UserCall user_call(const uint8_t *t) {
    // MSHCTX_LOCAL, and the data representation of this machine
    return (UserCall){.flags = 0x100000, .signature = 0x43525355, .format = t, .type = relative(t + 8)};
}
static void user_release(const Ndr *c, const uint8_t *t, void *memory) {
    if (t[0] == T_IP) {
        uint8_t *object = load(memory);
        store(memory, NULL);
        if (object)
            (*(uint32_t(__stdcall *const **)(void *))object)[2](object);
        return;
    }
    UserCall call = user_call(t);
    c->users[word16(t + 2)].release(&call.flags, memory);
}
static const uint8_t *interface_id(const Ndr *c, const uint8_t *t) {
    if (t[1] == T_CONSTANT_IID)
        return t + 2;
    int top = (t[2] & 0xf0) == 0x20;
    const uint8_t *from = top ? (const uint8_t *)c->stack : c->memory;
    unsigned offset = word16(t + 4);
    if (!from || (top && (offset % sizeof(Word) || offset >= c->stack_bytes)))
        return NULL;
    from = load(from + offset);
    return from && t[3] ? load(from) : from;
}
// MInterfacePointer: the length twice, then the reference.
static unsigned write_interface(Ndr *c, const uint8_t *t, uint8_t *memory, Mode mode) {
    const uint8_t *iid = interface_id(c, t);
    uint8_t *p = take(c->stream, 4, 8 + WXE_COM_REFERENCE, mode == WRITE);
    if (!iid)
        return NULL_REFERENCE;
    if (!p)
        return BAD_BOUND;
    if (mode == WRITE) {
        put32(p, WXE_COM_REFERENCE);
        put32(p + 4, WXE_COM_REFERENCE);
        return wxe_com_pack(load(memory), iid, p + 8);
    }
    for (unsigned i = 0; i < 16; ++i) // the reference begins with its IID
        if (p[8 + i] != iid[i])
            return BAD_STUB;
    return 0;
}
static unsigned write_user(Ndr *c, const uint8_t *t, uint8_t *memory, Mode mode) {
    const UserRoutines *user = &c->users[word16(t + 2)];
    if (mode == RELEASE) {
        user_release(c, t, memory);
        return 0;
    }
    if (t[0] == T_IP)
        return load(memory) ? write_interface(c, t, memory, mode) : 0;
    if (!take(c->stream, t[1] & 0x80 ? 8 : (t[1] & 15) + 1, 0, mode == WRITE))
        return BAD_BOUND;
    unsigned start = c->stream->pos;
    if (mode == VERIFY) { // only its routine knows the extent
        for (const Block *b = c->blocks; b; b = b->next)
            if (b->user && b->from == start) {
                c->stream->pos = b->to;
                return 0;
            }
        return BAD_STUB;
    }
    UserCall call = user_call(t);
    unsigned end = user->size(&call.flags, start, memory);
    if (end < start)
        return UNSUPPORTED_TYPE;
    if (end > c->stream->size)
        return BAD_BOUND;
    uint8_t *from = c->stream->data + start, *to = user->marshal(&call.flags, from, memory);
    if (!to || to < from || to > c->stream->data + end)
        return UNSUPPORTED_TYPE;
    c->stream->pos = start + (unsigned)(to - from);
    return 0;
}

static unsigned write_fixed(Ndr *c, const uint8_t *t, uint8_t *memory, Mode mode) {
    unsigned n;
    if (t[0] == T_USER) {
        if (!(t[1] & 0x80))
            return write_user(c, t, memory, mode);
        if (mode == RELEASE)
            return 0;
        uint8_t *mark = take(c->stream, 4, 4, mode == WRITE);
        if (!mark)
            return BAD_BOUND;
        if (mode == WRITE)
            put32(mark, 0x72657355); // "User"
        return 0;
    }
    if (is_pointer(t[0]) || t[0] == T_IP) {
        if (mode == RELEASE)
            return 0;
        const uint8_t *p = load(memory);
        if (!p && t[0] == T_RP)
            return NULL_REFERENCE;
        uint8_t *mark = take(c->stream, 4, 4, mode == WRITE);
        if (!mark)
            return BAD_BOUND;
        if (mode == WRITE)
            put32(mark, p ? 0x20000 + 4 * c->referents++ : 0);
        return 0;
    }
    switch (t[0]) {
    case T_BOGUS_STRUCT:
        if (mode != RELEASE && !take(c->stream, t[1] + 1, 0, mode == WRITE))
            return BAD_BOUND;
        return members(c, t, memory, mode, write_fixed);
    case T_BOGUS_ARRAY:
        n = word16(t + 2);
        if (conformant(t)) {
            if (!correlated(c, t + 4, &n))
                return BAD_BOUND;
            unsigned error = write_count(c, n, mode);
            if (error)
                return error;
        }
        if (mode != RELEASE && !take(c->stream, t[1] + 1, 0, mode == WRITE))
            return BAD_BOUND;
        return elements(c, t, memory, n, mode, write_fixed);
    case T_CARRAY: {
        if (!correlated(c, t + 4, &n) || n > WXE_RPC_MAX_BYTES / word16(t + 2))
            return BAD_BOUND;
        unsigned error = write_count(c, n, mode);
        return error ? error : write_block(c, t[1] + 1, memory, n * word16(t + 2), mode);
    }
    case T_STRUCT: case T_SMFARRAY: case T_LGFARRAY:
        return write_block(c, t[1] + 1, memory, memory_size(c, t), mode);
    case T_CSTRING: case T_WSTRING:
        return write_string(c, t, memory, mode);
    }
    if (t[0] == T_RANGE && mode == WRITE && !in_range(t, memory))
        return BAD_BOUND;
    unsigned size = base_wire(t[0] == T_RANGE ? t[1] & 15 : t[0]);
    return write_block(c, size, memory, size, mode);
}
static unsigned write_object(Ndr *c, const uint8_t *t, uint8_t *memory, Mode mode);
static unsigned write_pointee(Ndr *c, const uint8_t *t, uint8_t *memory, Mode mode) {
    if (!memory)
        return 0;
    if (++c->depth > MAX_DEPTH)
        return BAD_STUB;
    unsigned error = write_object(c, pointee(t), memory, mode);
    --c->depth;
    if (mode == RELEASE && c->release)
        c->release(memory);
    return error;
}
static unsigned write_deferred(Ndr *c, const uint8_t *t, uint8_t *memory, Mode mode) {
    if (is_pointer(t[0]))
        return write_pointee(c, t, load(memory), mode);
    if (!holds_pointers(c, t))
        return 0;
    if (is_user(t[0]))
        return write_user(c, t, memory, mode);
    if (t[0] == T_BOGUS_STRUCT)
        return members(c, t, memory, mode, write_deferred);
    unsigned n = word16(t + 2);
    if (conformant(t) && !correlated(c, t + 4, &n))
        return BAD_BOUND;
    return elements(c, t, memory, n, mode, write_deferred);
}
static unsigned write_object(Ndr *c, const uint8_t *t, uint8_t *memory, Mode mode) {
    // A reference pointer outside a structure has no marker of its own.
    if (t[0] == T_RP) {
        uint8_t *p = load(memory);
        return p || mode == RELEASE ? write_pointee(c, t, p, mode) : NULL_REFERENCE;
    }
    unsigned error = write_fixed(c, t, memory, mode);
    return error ? error : write_deferred(c, t, memory, mode);
}

static uint8_t *reserve(Ndr *c, unsigned n) {
    int local = c->local || c->request;
    c->local = 0;
    if (n > MAX_MEMORY - c->total)
        return NULL;
    Block *block = wxe_rpc_alloc(sizeof *block);
    uint8_t *p = !block ? NULL : local ? wxe_rpc_alloc(n ? n : 1) : c->allocate(n ? n : 1);
    if (!p) {
        wxe_rpc_free(block);
        return NULL;
    }
    c->total += n;
    block->next = c->blocks;
    block->memory = p;
    block->local = local;
    block->user = NULL;
    c->blocks = block;
    for (unsigned i = 0; i < n; ++i)
        p[i] = 0;
    return p;
}
// Memory of the stub's allocator passes to the caller with a good result.
static void discard(Ndr *c, int all) {
    while (c->blocks) {
        Block *block = c->blocks;
        c->blocks = block->next;
        if (block->user) {
            if (all)
                user_release(c, block->user, block->memory);
        } else if (block->local)
            wxe_rpc_free(block->memory);
        else if (all && c->release)
            c->release(block->memory);
        wxe_rpc_free(block);
    }
}

static unsigned read_interface(Ndr *c, const uint8_t *t, uint8_t *memory) {
    int present = load(memory) != NULL;
    store(memory, NULL);
    // A method can store an object where the caller passed none. The block
    // makes sure that this one is released, too.
    Block *block = wxe_rpc_alloc(sizeof *block);
    if (!block)
        return OUT_OF_MEMORY;
    *block = (Block){c->blocks, memory, 0, t, 0, 0};
    c->blocks = block;
    if (!present)
        return 0;
    uint8_t *p = take(c->stream, 4, 8 + WXE_COM_REFERENCE, 0);
    if (!p || word32(p) != WXE_COM_REFERENCE || word32(p + 4) != WXE_COM_REFERENCE)
        return BAD_STUB;
    void *object = NULL;
    unsigned error = wxe_com_unpack(p + 8, &object);
    store(memory, error ? NULL : object);
    return error;
}
static unsigned read_user(Ndr *c, const uint8_t *t, uint8_t *memory) {
    if (t[0] == T_IP)
        return read_interface(c, t, memory);
    if (!take(c->stream, t[1] & 0x80 ? 8 : (t[1] & 15) + 1, 0, 0))
        return BAD_STUB;
    Block *block = wxe_rpc_alloc(sizeof *block);
    if (!block)
        return OUT_OF_MEMORY;
    unsigned start = c->stream->pos;
    uint8_t *from = c->stream->data + start, *end = c->stream->data + c->stream->size;
    UserCall call = user_call(t);
    UserLimit limit = {NULL, &call.flags, end};
    wxe_user_limit_push(&limit);
    uint8_t *to = c->users[word16(t + 2)].unmarshal(&call.flags, from, memory);
    wxe_user_limit_pop(&limit);
    if (!to || to < from || to > end) {
        wxe_rpc_free(block);
        return BAD_STUB;
    }
    c->stream->pos = start + (unsigned)(to - from);
    *block = (Block){c->blocks, memory, 0, t, start, c->stream->pos};
    c->blocks = block;
    return 0;
}

static unsigned read_fixed(Ndr *c, const uint8_t *t, uint8_t *memory, Mode mode) {
    const uint8_t *p;
    if (t[0] == T_USER) {
        if (!(t[1] & 0x80))
            return read_user(c, t, memory);
        return (p = take(c->stream, 4, 4, 0)) && word32(p) ? 0 : BAD_STUB;
    }
    if (is_pointer(t[0]) || t[0] == T_IP) {
        // Until the second pass the pointer only records the marker.
        if (!(p = take(c->stream, 4, 4, 0)))
            return BAD_STUB;
        store(memory, (const void *)(Word)(word32(p) != 0));
        return 0;
    }
    switch (t[0]) {
    case T_BOGUS_STRUCT:
        return take(c->stream, t[1] + 1, 0, 0) ? members(c, t, memory, mode, read_fixed) : BAD_STUB;
    case T_BOGUS_ARRAY:
        return take(c->stream, t[1] + 1, 0, 0)
                   ? elements(c, t, memory, word16(t + 2), mode, read_fixed) : BAD_STUB;
    case T_STRUCT: case T_SMFARRAY: case T_LGFARRAY:
        if (!(p = take(c->stream, t[1] + 1, memory_size(c, t), 0)))
            return BAD_STUB;
        bytes(memory, p, memory_size(c, t));
        return 0;
    }
    unsigned kind = t[0] == T_RANGE ? t[1] & 15 : t[0], n = base_wire(kind);
    if (!(p = take(c->stream, n, n, 0)) || (t[0] == T_RANGE && !in_range(t, p)))
        return BAD_STUB;
    int negative = kind == T_INT3264 && p[3] & 0x80;
    for (unsigned i = n; i < base_memory(kind); ++i)
        memory[i] = negative ? 0xff : 0;
    bytes(memory, p, n);
    return 0;
}
static unsigned read_referent(Ndr *c, const uint8_t *t, uint8_t **out);
static unsigned read_deferred(Ndr *c, const uint8_t *t, uint8_t *memory, Mode mode) {
    if (is_pointer(t[0])) {
        uint8_t *p = NULL;
        int present = load(memory) != NULL;
        store(memory, NULL);
        unsigned error = present ? read_referent(c, pointee(t), &p) : 0;
        store(memory, p);
        return error;
    }
    if (!holds_pointers(c, t))
        return 0;
    if (is_user(t[0]))
        return read_user(c, t, memory);
    return t[0] == T_BOGUS_STRUCT ? members(c, t, memory, mode, read_deferred)
                                  : elements(c, t, memory, word16(t + 2), mode, read_deferred);
}
// Allocate and read one object. The counts in the stream size it, and each
// element has to be in the stream too. VERIFY checks the correlations.
static unsigned read_referent(Ndr *c, const uint8_t *t, uint8_t **out) {
    uint8_t *p, *memory;
    unsigned error;
    *out = NULL;
    if (++c->depth > MAX_DEPTH)
        return BAD_STUB;
    if (is_string(t[0])) {
        unsigned width = t[0] == T_WSTRING ? 2 : 1;
        if (!(p = take(c->stream, 4, 12, 0)))
            return BAD_STUB;
        unsigned maximum = word32(p), actual = word32(p + 8);
        if (word32(p + 4) || !actual || actual > maximum || maximum > WXE_RPC_MAX_BYTES / width)
            return BAD_BOUND;
        if (!(p = take(c->stream, width, actual * width, 0)) || p[(actual - 1) * width] ||
            p[actual * width - 1])
            return BAD_STUB;
        if (!(memory = reserve(c, maximum * width)))
            return OUT_OF_MEMORY;
        c->bytes = actual * width;
        bytes(memory, p, c->bytes);
    } else if (conformant(t)) {
        if (!(p = take(c->stream, 4, 4, 0)))
            return BAD_STUB;
        unsigned n = word32(p), left = c->stream->size - c->stream->pos;
        unsigned size = t[0] == T_CARRAY ? word16(t + 2) : memory_size(c, array_element(c, t));
        if (n > left || n > MAX_MEMORY / size)
            return BAD_BOUND;
        if (t[0] == T_CARRAY) {
            if (!(p = take(c->stream, t[1] + 1, n * size, 0)))
                return BAD_STUB;
            if (!(memory = reserve(c, n * size)))
                return OUT_OF_MEMORY;
            bytes(memory, p, n * size);
        } else {
            if (!take(c->stream, t[1] + 1, 0, 0))
                return BAD_STUB;
            if (!(memory = reserve(c, n * size)))
                return OUT_OF_MEMORY;
            if ((error = elements(c, t, memory, n, WRITE, read_fixed)) ||
                (holds_pointers(c, t) && (error = elements(c, t, memory, n, WRITE, read_deferred))))
                return error;
        }
        c->bytes = n * size;
    } else {
        unsigned size = memory_size(c, t);
        if (!(memory = reserve(c, size)))
            return OUT_OF_MEMORY;
        if (t[0] == T_RP)
            store(memory, (const void *)(Word)1); // no marker, never null
        else if ((error = read_fixed(c, t, memory, WRITE)))
            return error;
        if ((error = read_deferred(c, t, memory, WRITE)))
            return error;
        c->bytes = size;
    }
    --c->depth;
    *out = memory;
    return 0;
}
