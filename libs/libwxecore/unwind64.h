// SPDX-License-Identifier: MIT
// x64 PE function tables. All image offsets are RVAs, including chained
// unwind records. Never treat a failed table lookup as a valid handler.
#pragma once
typedef struct {
    U32 begin, end, unwind;
} Function;
typedef struct {
    Byte *base;
    U32 size;
    Function *functions;
    U32 count, dynamic;
} Image;
typedef struct {
    void *xmm[16], *gpr[16];
} Nonvolatile;
typedef struct {
    U64 low, high;
} Stack;

static Stack user_stack(void) {
    Stack s;
    __asm__ volatile("movq %%gs:0x10, %0; movq %%gs:0x08, %1" : "=r"(s.low), "=r"(s.high));
    return s;
}
static int in_stack(Stack s, U64 at, U64 len) {
    return at >= s.low && at <= s.high && len <= s.high - at;
}
// A dynamic table describes ordinary process memory, possibly a sparse
// reservation. Check each region before reading unwind metadata.
IMPORT size_t VirtualQuery(const void *, void *, size_t);
static int dynamic_access(U64 at, U64 bytes, int execute) {
    struct {
        U64 base, allocation;
        U32 initial, partition;
        U64 size;
        U32 state, protect, type, pad;
    } region;
    while (bytes) {
        if (VirtualQuery((void *)at, &region, sizeof region) != sizeof region ||
            region.state != 0x1000 || (region.protect & 0x100) ||
            !(region.protect & (execute ? 0xf0 : 0xee)) || at < region.base ||
            at - region.base >= region.size)
            return 0;
        U64 available = region.size - (at - region.base);
        if (bytes <= available) return 1;
        if (available > UINT64_MAX - at) return 0;
        at += available;
        bytes -= available;
    }
    return 1;
}

static void *span(const Image *img, U64 off, U64 n) {
    if (off >= img->size || n > img->size - off) return NULL;
    if (img->dynamic && !dynamic_access((U64)img->base + off, n, 0)) return NULL;
    return img->base + off;
}
static U32 read32(const Byte *p) {
    return p[0] | p[1] << 8 | p[2] << 16 | (U32)p[3] << 24;
}
static void duplicate(void *to, const void *from, size_t n) {
    Byte *out = to;
    const Byte *in = from;
    for (size_t i = 0; i < n; ++i)
        out[i] = in[i];
}

// The native loader tracks actual mapped ranges even for relocated DLLs.
// Page zero of every loader-accepted PE contains its DOS header.
static int image_at(U64 pc, Image *img) {
    Byte *base = RtlPcToFileHeader((void *)pc, NULL);
    if (!base || base[0] != 'M' || base[1] != 'Z')
        return 0;
    U32 nt = read32(base + 60);
    if (nt > (1u << 20) || RtlPcToFileHeader(base + nt + 167, NULL) != base ||
        read32(base + nt) != 0x4550)
        return 0;
    const Byte *opt = base + nt + 24;
    U32 size = read32(opt + 56);
    if (opt[0] != 0x0b || opt[1] != 2 || size < nt + 168 || pc - (U64)base >= size ||
        RtlPcToFileHeader(base + size - 1, NULL) != base)
        return 0;
    img->dynamic = 0;
    img->base = base;
    img->size = size;
    img->functions = NULL;
    img->count = 0;
    if (read32(opt + 108) <= 3)
        return 1;
    U32 rva = read32(opt + 136), bytes = read32(opt + 140);
    if (!bytes)
        return 1;
    if (!rva || (rva & 3) || bytes % sizeof(Function))
        return 0;
    img->functions = span(img, rva, bytes);
    img->count = bytes / sizeof(Function);
    return img->functions != NULL;
}

// The caller owns the sorted table and keeps existing entries immutable
// for the registration lifetime. Publish new entries only after validation.
enum { TABLE_LIMIT = 128 };
typedef struct {
    U64 id;
    Image image;
    U32 capacity;
} GrowableTable;
static GrowableTable tables[TABLE_LIMIT];
static Byte tables_busy;
static U64 next_table;
static void lock_tables(void) {
    while (__atomic_test_and_set(&tables_busy, __ATOMIC_ACQUIRE)) __builtin_ia32_pause();
}
static void unlock_tables(void);

EXPORT U32 RtlAddGrowableFunctionTable(void **, Function *, U32, U32, U64, U64);
// The range of a fixed table ends with its last function and unwind data.
// The table pointer identifies the registration.
EXPORT Byte RtlAddFunctionTable(Function *entries, U32 count, U64 base) {
    if (!entries || !count || count > (1u << 20) ||
        !dynamic_access((U64)entries, (U64)count * sizeof(Function), 0)) return 0;
    U32 end = 4;
    for (U32 i = 0; i < count; ++i) {
        if (entries[i].unwind > UINT32_MAX - 4) return 0;
        if (entries[i].end > end) end = entries[i].end;
        if (entries[i].unwind + 4 > end) end = entries[i].unwind + 4;
    }
    void *handle;
    return !RtlAddGrowableFunctionTable(&handle, entries, count, count, base, base + end);
}
EXPORT Byte RtlDeleteFunctionTable(Function *entries) {
    int found = 0;
    lock_tables();
    for (unsigned i = 0; entries && i < TABLE_LIMIT && !found; ++i) {
        if (!tables[i].id || tables[i].image.functions != entries) continue;
        tables[i] = (GrowableTable){0};
        found = 1;
    }
    unlock_tables();
    return found;
}
static void unlock_tables(void) {
    __atomic_clear(&tables_busy, __ATOMIC_RELEASE);
}

static int valid_functions(const Image *img, U32 count) {
    if (!dynamic_access((U64)img->functions, (U64)count * sizeof(Function), 0)) return 0;
    for (U32 i = img->count; i < count; ++i) {
        const Function *f = &img->functions[i];
        if (f->begin >= f->end || f->end > img->size || (f->unwind & 3) ||
            f->unwind > img->size - 4 || (i && f[-1].end > f->begin))
            return 0;
    }
    return 1;
}

EXPORT U32 RtlAddGrowableFunctionTable(void **out, Function *entries, U32 count,
                                      U32 capacity, U64 start, U64 end) {
    const U32 invalid = 0xc000000d;
    if (!out || !entries || !capacity || count > capacity || capacity > (1u << 20) ||
        !start || end <= start || end - start > UINT32_MAX || end - start < 4)
        return invalid;
    Image img = {(Byte *)start, (U32)(end - start), entries, 0, 1};
    if (!valid_functions(&img, count)) return invalid;
    img.count = count;
    lock_tables();
    GrowableTable *free_slot = NULL;
    for (unsigned i = 0; i < TABLE_LIMIT; ++i) {
        GrowableTable *t = &tables[i];
        U64 base = (U64)t->image.base;
        if (!t->id)
            free_slot = t;
        else if (start < base + t->image.size && end > base) {
            unlock_tables();
            return invalid;
        }
    }
    if (!free_slot) {
        unlock_tables();
        return 0xc0000017;
    }
    U64 id = ++next_table;
    *free_slot = (GrowableTable){id, img, capacity};
    unlock_tables();
    *out = (void *)id;
    return 0;
}
EXPORT void RtlGrowFunctionTable(void *handle, U32 count) {
    if (!handle) return;
    lock_tables();
    for (unsigned i = 0; i < TABLE_LIMIT; ++i) {
        GrowableTable *t = &tables[i];
        if (t->id != (U64)handle) continue;
        if (count > t->image.count && count <= t->capacity && valid_functions(&t->image, count))
            t->image.count = count;
        break;
    }
    unlock_tables();
}
EXPORT void RtlDeleteGrowableFunctionTable(void *handle) {
    if (!handle) return;
    lock_tables();
    for (unsigned i = 0; i < TABLE_LIMIT; ++i)
        if (tables[i].id == (U64)handle) tables[i] = (GrowableTable){0};
    unlock_tables();
}

static int unwind_image(U64 pc, Image *img) {
    if (image_at(pc, img)) return 1;
    lock_tables();
    int found = 0;
    for (unsigned i = 0; i < TABLE_LIMIT; ++i) {
        GrowableTable *t = &tables[i];
        if (t->id && pc - (U64)t->image.base < t->image.size) {
            *img = t->image;
            found = 1;
            break;
        }
    }
    unlock_tables();
    return found;
}

static Function *lookup(const Image *img, U64 pc) {
    U64 rva = pc - (U64)img->base;
    U32 lo = 0, hi = img->count;
    while (lo < hi) {
        U32 mid = lo + (hi - lo) / 2;
        Function *f = &img->functions[mid];
        if (rva < f->begin)
            hi = mid;
        else if (rva >= f->end)
            lo = mid + 1;
        else
            return f;
    }
    return NULL;
}

EXPORT Function *RtlLookupFunctionEntry(U64 pc, U64 *base, void *history) {
    (void)history;
    Image img;
    if (!base || !unwind_image(pc, &img))
        return NULL;
    *base = (U64)img.base;
    return lookup(&img, pc);
}

typedef struct {
    U64 frame;
    U32 flags;
    void *handler, *data;
} Landing;

static int pop64(Context *ctx, Stack stack, U64 *value) {
    U64 rsp = ctx->reg[4];
    if (!in_stack(stack, rsp, 8))
        return 0;
    duplicate(value, (void *)rsp, 8);
    ctx->reg[4] = rsp + 8;
    return 1;
}

static int unwind(const Image *img, U64 pc, Function *f, Context *ctx, Landing *out, Nonvolatile *ptrs) {
    Stack stack = user_stack();
    clear(out, sizeof(*out));
    out->frame = ctx->reg[4];
    if (!in_stack(stack, out->frame, 8))
        return 0;
    if (!f)
        return pop64(ctx, stack, &ctx->rip);
    U64 rva = pc - (U64)img->base;
    for (unsigned depth = 0; depth < 16; ++depth) {
        if (((depth || !img->dynamic) && !span(img, (U64)f - (U64)img->base, sizeof(*f))) ||
            f->begin >= f->end || f->end > img->size || !f->unwind || (f->unwind & 3))
            return 0;
        Byte *head = span(img, f->unwind, 4);
        if (!head || ((head[0] & 7) != 1 && (head[0] & 7) != 2))
            return 0;
        unsigned flags = head[0] >> 3, n = head[2], fp = head[3] & 15;
        if (flags > 4 || !span(img, f->unwind, 4 + 2 * ((n + 1) & ~1u)))
            return 0;
        U64 offset = depth ? UINT32_MAX : rva - f->begin;
        Byte *codes = head + 4;
        // Version 2 prefixes the prolog operations with UWOP_EPILOG slots.
        // The first carries a common size and an optional final epilog.
        // The rest are 12-bit distances back from EndAddress, or padding.
        // Do not apply a full prolog reversal to a partially restored stack.
        unsigned start = 0;
        if ((head[0] & 7) == 2 && n && (codes[1] & 15) == 6) {
            unsigned len = codes[0], last = codes[1] >> 4;
            U32 size = f->end - f->begin;
            if (!len || len > size || last > 1 || (last && !depth && offset >= size - len))
                return 0;
            unsigned found = last;
            start = 1;
            while (start < n && (codes[2 * start + 1] & 15) == 6) {
                Byte *op = codes + 2 * start++;
                unsigned distance = op[0] | ((op[1] >> 4) << 8);
                if (!distance)
                    break;
                if (distance < len || distance > size ||
                    (!depth && offset >= size - distance && offset < size - distance + len))
                    return 0;
                found = 1;
            }
            if (!found)
                return 0;
        }
        U64 frame = ctx->reg[4];
        if (fp && offset >= head[1])
            frame = ctx->reg[fp] - 16u * (head[3] >> 4);
        if (!in_stack(stack, frame, 8))
            return 0;
        for (unsigned i = start; i < n;) {
            Byte *op = codes + 2 * i;
            unsigned code = op[1] & 15, info = op[1] >> 4;
            unsigned extra = code == 1 ? info + 1 : (code == 4 || code == 8) ? 1 :
                             (code == 5 || code == 9) ? 2 : 0;
            if (extra > 2 || extra >= n - i)
                return 0;
            i += 1 + extra;
            if (op[0] > offset)
                continue; // the corresponding prolog operation has not run
            U64 operand = extra == 2 ? read32(op + 2) : extra ? op[2] | op[3] << 8 : 0;
            switch (code) {
            case 0: // PUSH_NONVOL
                if (info == 4)
                    return 0;
                if (ptrs)
                    ptrs->gpr[info] = (void *)ctx->reg[4];
                if (!pop64(ctx, stack, &ctx->reg[info]))
                    return 0;
                break;
            case 1: // ALLOC_LARGE
                ctx->reg[4] += info ? operand : operand * 8;
                break;
            case 2: // ALLOC_SMALL
                ctx->reg[4] += 8 + info * 8;
                break;
            case 3: // SET_FPREG
                if (!fp)
                    return 0;
                frame = ctx->reg[fp] - 16u * (head[3] >> 4);
                ctx->reg[4] = frame;
                break;
            case 4: case 5: case 8: case 9: {
                unsigned size = code >= 8 ? 16 : 8;
                U64 where = frame + operand * (extra == 1 ? size : 1);
                if (!in_stack(stack, where, size))
                    return 0;
                if (size == 16) {
                    duplicate(ctx->fx + 160 + 16 * info, (void *)where, size);
                    if (ptrs)
                        ptrs->xmm[info] = (void *)where;
                } else {
                    if (info == 4)
                        return 0;
                    duplicate(&ctx->reg[info], (void *)where, size);
                    if (ptrs)
                        ptrs->gpr[info] = (void *)where;
                }
                break;
            }
            default:
                return 0; // machine frames or unknown encodings
            }
            if (!in_stack(stack, ctx->reg[4], 8))
                return 0;
        }
        out->frame = frame;
        U32 tail = f->unwind + 4 + 2 * ((n + 1) & ~1u);
        if (flags == 4) {
            f = span(img, tail, sizeof(*f));
            if (!f)
                return 0;
            continue;
        }
        if (flags && offset >= head[1]) {
            Byte *entry = span(img, tail, 4);
            if (!entry || !read32(entry) || !(out->handler = span(img, read32(entry), 1)))
                return 0;
            out->data = entry + 4;
            out->flags = flags;
        }
        return pop64(ctx, stack, &ctx->rip);
    }
    return 0;
}

EXPORT void *RtlVirtualUnwind(U32 type, U64 base, U64 pc, Function *function, Context *ctx,
                              void **data, U64 *frame, Nonvolatile *ptrs) {
    Image img;
    Landing land;
    Context next;
    if (!ctx || !frame || !function || !unwind_image(pc, &img) || (U64)img.base != base ||
        lookup(&img, pc) != function)
        return NULL;
    duplicate(&next, ctx, sizeof(next));
    if (!unwind(&img, pc, function, &next, &land, ptrs))
        return NULL;
    duplicate(ctx, &next, sizeof(next));
    *frame = land.frame;
    if (data)
        *data = land.flags & type ? land.data : NULL;
    return land.flags & type ? land.handler : NULL;
}
