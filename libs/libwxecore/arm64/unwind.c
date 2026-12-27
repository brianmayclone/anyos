// SPDX-License-Identifier: MIT
// Native ARM64 user-mode unwind interpreter, shared by ntdll and host tests.
// Format: https://learn.microsoft.com/cpp/build/arm64-exception-handling
#include "seh.h"

enum { TO_CALL = 0x20000000, MAX_CODES = 255 * 4 };

typedef struct {
    U32 length;                 // instruction count
    U32 mode;                   // 0 full, 1 packed, 2 packed fragment
    U32 scopes, bytes, single;
    const U8 *scope, *code;
    U32 handler;
    const U8 *data;
} Description;

static U32 word(const U8 *p) {
    return p[0] | (U32)p[1] << 8 | (U32)p[2] << 16 | (U32)p[3] << 24;
}

static int range(U32 size, U32 rva, U32 bytes) {
    return rva <= size && bytes <= size - rva;
}

static int describe(const U8 *image, U32 size, const Function *fn, Description *d) {
    if (!fn || !image || (U64)image > ~(U64)0 - size || (fn->begin & 3)) return 0;
    U32 data = fn->data;
    d->mode = data & 3;
    if (d->mode == 3 || !data) return 0; // WXE does not accept linked records
    if (d->mode) {
        d->length = (data >> 2) & 2047;
    } else {
        if (!range(size, data, 4)) return 0;
        U32 h = word(image + data);
        U32 at = data + 4;
        if (h & (3u << 18)) return 0;
        d->length = h & 0x3ffff;
        d->single = (h >> 21) & 1;
        d->scopes = (h >> 22) & 31;
        d->bytes = (h >> 27) * 4;
        if (!(h >> 22)) {
            if (!range(size, at, 4)) return 0;
            U32 ext = word(image + at);
            if (ext >> 24) return 0;
            d->scopes = ext & 65535;
            d->bytes = (ext >> 16) * 4;
            at += 4;
        }
        U32 table = d->single ? 0 : d->scopes * 4;
        if (!d->bytes || !range(size, at, table + d->bytes)) return 0;
        d->scope = image + at;
        d->code = d->scope + table;
        at += table + d->bytes;
        d->handler = 0;
        d->data = 0;
        if (h & (1u << 20)) {
            if (!range(size, at, 4)) return 0;
            d->handler = word(image + at);
            if (!d->handler || (d->handler & 3) || !range(size, d->handler, 4)) return 0;
            d->data = image + at + 4;
        }
    }
    return d->length && range(size, fn->begin, d->length * 4);
}

enum Kind {
    SKIP, ALLOC, FP, X, D, Q, LRPAIR, MORE, END, CHAIN,
    MACHINE, CONTEXT_FRAME, CLEAR_CALL, AUTH
};

// For a pre-indexed store, 'bytes' is the SP increment after loading.
// Otherwise it is the offset of the saved register from the current SP.
typedef struct {
    U32 bytes;
    U8 kind, reg, count, post;
} Op;

static Op save(U8 kind, U32 reg, U32 count, U32 bytes, U32 post) {
    return (Op){bytes, kind, (U8)reg, (U8)count, (U8)post};
}

static Op simple(U8 kind, U32 bytes) {
    return save(kind, 0, 0, bytes, 0);
}

static int valid(Op op) {
    U32 top = op.reg + op.count;
    if (op.kind == X) return top <= 31;
    if (op.kind == LRPAIR) return op.reg <= 29;
    if (op.kind == D || op.kind == Q) return top <= 32;
    return 1;
}

// Decode exactly one instruction. save_next precedes the base pair in
// unwind order. Combining the remaining pairs after partial skips restores
// just the unexecuted suffix of an epilog, with one final writeback.
static U32 decode(const U8 *p, U32 remain, U32 more, Op *op) {
    U32 a = p[0], n = 1;
    if ((a >= 0xc0 && a < 0xe0) || a == 0xe2) n = 2;
    if (a == 0xe0) n = 4;
    if (a == 0xe7) n = 3;
    if (n > remain || more > 30) return 0;
    U32 b = n > 1 ? p[1] : 0;
    U32 pair = 2 + more;
    U32 r = ((a & 3) << 2) | (b >> 6);
    U32 z = b & 63;
    if (a < 0x20) *op = simple(ALLOC, a * 16);
    else if (a < 0x40) *op = save(X, 19, pair, (a & 31) * 8, 1);
    else if (a < 0x80) *op = save(X, 29, 2, (a & 63) * 8, 0);
    else if (a < 0xc0) *op = save(X, 29, 2, ((a & 63) + 1) * 8, 1);
    else if (a < 0xc8) *op = simple(ALLOC, ((a & 7) * 256 + b) * 16);
    else if (a < 0xd0) {
        U32 pre = (a >> 2) & 1;
        *op = save(X, 19 + r, pair, (z + pre) * 8, pre);
    } else if (a < 0xd4) *op = save(X, 19 + r, 1, z * 8, 0);
    else if (a < 0xd6) *op = save(X, 19 + (a & 1) * 8 + (b >> 5), 1, ((b & 31) + 1) * 8, 1);
    else if (a < 0xd8) *op = save(LRPAIR, 19 + 2 * (r & 7), 2, z * 8, 0);
    else if (a < 0xdc) {
        U32 pre = (a >> 1) & 1;
        *op = save(D, 8 + (r & 7), pair, (z + pre) * 8, pre);
    } else if (a < 0xde) *op = save(D, 8 + (r & 7), 1, z * 8, 0);
    else if (a == 0xde) *op = save(D, 8 + (b >> 5), 1, ((b & 31) + 1) * 8, 1);
    else if (a == 0xe0) *op = simple(ALLOC, (b * 65536 + p[2] * 256 + p[3]) * 16);
    else if (a == 0xe1 || a == 0xe2) *op = simple(FP, b * 8);
    else if (a == 0xe3) *op = simple(SKIP, 0);
    else if (a == 0xe4) *op = simple(END, 0);
    else if (a == 0xe5) *op = simple(CHAIN, 0);
    else if (a == 0xe6) *op = simple(MORE, 0);
    else if (a == 0xe7) {
        U32 form = p[2] >> 6, pre = b >> 5 & 1, two = b >> 6 & 1;
        if ((b & 128) || form == 3) return 0;
        U32 scale = form == 2 || pre || two ? 16 : 8;
        *op = save(X + form, b & 31, two ? pair : 1, ((p[2] & 63) + pre) * scale, pre);
    } else if (a == 0xe9) *op = simple(MACHINE, 0);
    else if (a == 0xea) *op = simple(CONTEXT_FRAME, 0);
    else if (a == 0xec) *op = simple(CLEAR_CALL, 0);
    else if (a == 0xfc) *op = simple(AUTH, 0);
    else return 0; // No SVE/SME, kernel trap frames or ARM64EC in native WXE.
    if (more && op->kind != MORE && op->count != pair) return 0;
    return valid(*op) ? n : 0;
}

typedef struct {
    Context c;
    Pointers ptrs;
    Bounds stack;
    int explicit_pc;
} State;

static int set_sp(State *s, U64 sp) {
    if ((sp & 15) || sp < s->c.sp || sp > s->stack.high) return 0;
    s->c.sp = sp;
    return 1;
}

static int advance(State *s, U32 bytes) {
    return bytes <= s->stack.high - s->c.sp && set_sp(s, s->c.sp + bytes);
}

static int restore(State *s, Op op) {
    Context *c = &s->c;
    U32 stride = op.kind == Q ? 16 : 8;
    U32 offset = op.post ? 0 : op.bytes;
    if ((U64)offset + op.count * stride > s->stack.high - c->sp) return 0;
    for (U32 i = 0; i < op.count; i++) {
        U32 reg = op.kind == LRPAIR && i ? 30 : op.reg + i;
        U64 *slot = (U64 *)(c->sp + offset + i * stride);
        U64 value;
        __builtin_memcpy(&value, slot, 8);
        if (op.kind == X || op.kind == LRPAIR) {
            c->x[reg] = value;
            if (reg >= 19) s->ptrs.x[reg - 19] = slot;
        } else {
            c->v[reg].lo = value;
            if (op.kind == Q) __builtin_memcpy(&c->v[reg].hi, slot + 1, 8);
            if (reg >= 8 && reg <= 15) s->ptrs.d[reg - 8] = slot;
        }
    }
    return !op.post || advance(s, op.bytes);
}

static int apply(State *s, Op op) {
    Context *c = &s->c;
    switch (op.kind) {
    case SKIP: return 1;
    case ALLOC: return advance(s, op.bytes);
    case FP: return c->x[29] >= op.bytes && set_sp(s, c->x[29] - op.bytes);
    case X: case D: case Q: case LRPAIR: return restore(s, op);
    case AUTH:
#if defined(_M_ARM64)
        // AUTIB1716 is a hint on CPUs without pointer authentication.
        __asm__ volatile ("mov x16, %1\n mov x17, %0\n hint #14\n mov %0, x17"
            : "+r"(c->x[30]) : "r"(c->sp) : "x16", "x17");
#endif
        return 1;
    case MACHINE: {
        if (s->stack.high - c->sp < 16) return 0;
        U64 saved[2];
        __builtin_memcpy(saved, (const void *)c->sp, 16);
        if (!set_sp(s, saved[0])) return 0;
        c->pc = saved[1];
        c->flags &= ~TO_CALL;
        break;
    }
    case CONTEXT_FRAME: {
        if (s->stack.high - c->sp < sizeof(Context)) return 0;
        Context *saved = (Context *)c->sp;
        U64 original_sp = c->sp;
        for (U32 i = 19; i <= 30; i++) s->ptrs.x[i - 19] = &saved->x[i];
        for (U32 i = 8; i <= 15; i++) s->ptrs.d[i - 8] = &saved->v[i].lo;
        c->flags = (c->flags & ~TO_CALL) | (saved->flags & TO_CALL);
        __builtin_memcpy(&c->cpsr, &saved->cpsr, __builtin_offsetof(Context, debug) - 4);
        // Validate the copied SP, never a separate load of the source frame.
        if ((c->sp & 15) || c->sp < original_sp || c->sp > s->stack.high) return 0;
        break;
    }
    case CLEAR_CALL:
        c->pc = c->x[30];
        c->flags &= ~TO_CALL;
        break;
    default: return 0;
    }
    s->explicit_pc = 1;
    return 1;
}

// Construct the canonical packed sequence directly in unwind order. The
// most registers possible take 5 integer pairs, LR, and 4 floating pairs.
// Four home stores, the two-part local allocation, FP/LR, FP and PAC fit.
static int packed(State *s, U32 data, U32 len, U32 pos) {
    U32 nf = (data >> 13) & 7, ni = (data >> 16) & 15;
    U32 home = (data >> 20) & 1, cr = (data >> 21) & 3;
    U32 frame = (data >> 23) * 16;
    if (nf) nf++;
    U32 ints = ni + (cr == 1), slots = ints + nf;
    U32 saves = ((slots * 8 + home * 64) + 15) & ~15u;
    if (ni > 10 || saves > frame) return 0;
    U32 locals = frame - saves;
    if (cr >= 2 && locals < 16) return 0;

    Op ops[20];
    U32 n = 0;
    if (cr >= 2) {
        ops[n++] = simple(FP, 0);
        if (locals <= 512) {
            ops[n++] = save(X, 29, 2, locals, 1);
            locals = 0;
        } else {
            ops[n++] = save(X, 29, 2, 0, 0);
        }
    }
    if (locals > 4080) {
        ops[n++] = simple(ALLOC, locals - 4080);
        locals = 4080;
    }
    if (locals) ops[n++] = simple(ALLOC, locals);
    for (U32 i = 0; i < home * 4; i++) ops[n++] = simple(SKIP, 0);
    for (U32 i = nf; i;) {
        U32 count = (i & 1) ? 1 : 2;
        i -= count;
        U32 offset = (ints + i) * 8;
        ops[n++] = save(D, 8 + i, count, offset ? offset : saves, !offset);
    }
    if (cr == 1) {
        if (ni & 1) {
            ni--;
            ops[n++] = save(LRPAIR, 19 + ni, 2, ni * 8, 0);
            // There is no pre-indexed store for x19,lr in the packed form.
            if (!ni) ops[n++] = simple(ALLOC, saves);
        } else {
            ops[n++] = save(X, 30, 1, ni ? ni * 8 : saves, !ni);
        }
    }
    for (U32 i = ni; i;) {
        U32 count = (i & 1) ? 1 : 2;
        i -= count;
        ops[n++] = save(X, 19 + i, count, i ? i * 8 : saves, !i);
    }
    if (!slots && home) ops[n++] = simple(ALLOC, saves);
    if (cr == 2) ops[n++] = simple(AUTH, 0);

    U32 skip = 0;
    if ((data & 3) == 1) {
        // The epilog omits setup of FP and argument homing. Its last
        // instruction is the return (or tail branch).
        U32 tail = n + 1 - (cr >= 2) - home * 4;
        if (n + tail > len) return 0;
        if (pos < n) skip = n - pos;
        else if (pos >= len - tail) {
            skip = pos - (len - tail);
            if (!s) return 1;
            for (U32 i = 0; i < n; i++) {
                if (ops[i].kind == FP || ops[i].kind == SKIP) continue;
                if (skip) skip--;
                else if (!apply(s, ops[i])) return 0;
            }
            return 1;
        }
    }
    if (s) for (U32 i = skip; i < n; i++) if (!apply(s, ops[i])) return 0;
    return 1;
}

// Mark instruction boundaries and lengths once, even for many scopes using
// the same suffix. A chain stops the instruction count but its parent codes
// still execute. Unused bytes after the last end pad to a DWORD boundary.
static int lengths(const Description *d, U16 *span) {
    U32 at = 0, start = 0, more = 0;
    int ended = 0;
    while (at < d->bytes) {
        if (ended && d->bytes - at <= 3) {
            U32 i = at;
            while (i < d->bytes && (d->code[i] == 0xe3 || !d->code[i])) i++;
            if (i == d->bytes) break;
        }
        Op op;
        U32 size = decode(d->code + at, d->bytes - at, more, &op);
        if (!size) return 0;
        more = op.kind == MORE ? more + 2 : 0;
        ended = op.kind == END;
        if (ended || op.kind == CHAIN) {
            U16 count = 1; // include the implied epilog branch
            span[at] = count;
            for (U32 i = at; i > start;) {
                i--;
                if (span[i]) {
                    count += span[i] - 1;
                    span[i] = count;
                }
            }
            start = at + size;
        } else {
            span[at] = op.kind == MACHINE || op.kind == CONTEXT_FRAME || op.kind == CLEAR_CALL ? 1 : 2;
        }
        at += size;
    }
    return ended;
}

static int full(State *s, const Description *d, U32 pos, Unwind *out) {
    U16 span[MAX_CODES] = {0};
    if (!lengths(d, span)) return 0;
    U32 prolog = span[0] - 1;
    if (prolog > d->length) return 0;
    U32 at = 0, skip = pos < prolog ? prolog - pos : 0;
    int body = pos >= prolog;
    U32 end = prolog;
    for (U32 i = 0; i < (d->single ? 1 : d->scopes); i++) {
        U32 offset, start;
        if (d->single) {
            offset = d->scopes;
            if (offset >= d->bytes || !span[offset] || span[offset] > d->length) return 0;
            start = d->length - span[offset];
        } else {
            U32 scope = word(d->scope + 4 * i);
            start = scope & 0x3ffff;
            offset = scope >> 22;
            if ((scope & 0x3c0000) || offset >= d->bytes || !span[offset]) return 0;
        }
        if (start < end || start + span[offset] > d->length) return 0;
        end = start + span[offset];
        if (pos >= start && pos < end) {
            at = offset;
            skip = pos - start;
            body = 0;
        }
    }
    if (!s) return 1;
    if (body) {
        out->handler = d->handler;
        out->data = d->data;
    }
    U32 more = 0;
    while (at < d->bytes) {
        Op op;
        U32 n = decode(d->code + at, d->bytes - at, more, &op);
        if (!n) return 0;
        at += n;
        if (op.kind == END) return !skip;
        if (op.kind == CHAIN) continue;
        if (skip) {
            if (op.kind != MACHINE && op.kind != CONTEXT_FRAME && op.kind != CLEAR_CALL) skip--;
            continue;
        }
        if (op.kind == MORE) {
            more += 2;
            continue;
        }
        if (!apply(s, op)) return 0;
        more = 0;
    }
    return 0;
}

U32 wxe_length(const U8 *image, U32 size, const Function *fn) {
    Description d;
    if (!describe(image, size, fn, &d)) return 0;
    if (d.mode ? !packed(0, fn->data, d.length, 0) : !full(0, &d, 0, 0)) return 0;
    return d.length * 4;
}

int wxe_unwind(const U8 *image, U32 size, U32 pc, const Function *fn,
               Context *ctx, Bounds stack, Pointers *ptrs, Unwind *out) {
    Description d;
    if (!ctx || !out || !stack.low || stack.low > stack.high || !describe(image, size, fn, &d)
        || (pc & 3) || pc < fn->begin || (pc - fn->begin) / 4 >= d.length
        || (ctx->sp & 15) || ctx->sp < stack.low || ctx->sp > stack.high) return 0;
    U32 pos = (pc - fn->begin) / 4;
    // Do not publish a partially restored context on malformed metadata or
    // a failing stack access. The caller retains pointers for unsaved regs.
    State s;
    s.c = *ctx;
    s.c.flags |= TO_CALL;
    s.stack = stack;
    s.explicit_pc = 0;
    if (ptrs) s.ptrs = *ptrs;
    Unwind result = {0};
    if (d.mode ? !packed(&s, fn->data, d.length, pos) : !full(&s, &d, pos, &result)) return 0;
    if (!s.explicit_pc) s.c.pc = s.c.x[30];
    result.frame = s.c.sp;
    result.flags = s.c.flags & TO_CALL;
    *ctx = s.c;
    if (ptrs) *ptrs = s.ptrs;
    *out = result;
    return 1;
}
