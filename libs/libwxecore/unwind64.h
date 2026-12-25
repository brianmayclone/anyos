// SPDX-License-Identifier: MIT
// x64 PE function tables. All image offsets are RVAs, including chained
// unwind records. Never treat a failed table lookup as a valid handler.
#pragma once
typedef struct {
    U32 begin, end, unwind;
} Function;
typedef Function *(*FindFunction)(U64 pc, void *context);
typedef struct {
    Byte *base;
    U32 size;
    Function *functions;
    U32 count, dynamic;
    FindFunction find; // instead of a table
    void *context;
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
    img->find = NULL;
    img->base = base;
    img->size = size;
    img->functions = NULL;
    img->count = 0;
    if (read32(opt + 108) <= 3)
        return 1;
    U32 rva = read32(opt + 136), bytes = read32(opt + 140);
    if (!bytes)
        return 1;
    if (!rva || (rva & 3))
        return 0;
    // Precompiled .NET images end the table with a lone sentinel value. Only
    // complete entries count.
    img->functions = span(img, rva, bytes);
    img->count = bytes / sizeof(Function);
    return img->functions != NULL;
}

// The caller owns the sorted table and keeps existing entries immutable
// for the registration lifetime. Publish new entries only after validation.
enum { TABLE_LIMIT = 4096 };
typedef struct {
    U64 id;
    Image image;
    U32 capacity;
} GrowableTable;
static GrowableTable tables[TABLE_LIMIT];
static Byte tables_busy;
static unsigned tables_used; // no entry was ever used from here on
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
    for (unsigned i = 0; entries && i < tables_used && !found; ++i) {
        // A callback has no table and is named by its identifier.
        if (!tables[i].id || (tables[i].image.find ? (U64)entries != tables[i].id
                                                   : tables[i].image.functions != entries)) continue;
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

// Assigns an identifier unless the caller brings one.
static U32 add_table(U64 *id, const Image *img, U32 capacity) {
    U64 start = (U64)img->base, end = start + img->size;
    lock_tables();
    unsigned slot = tables_used;
    for (unsigned i = 0; i < tables_used; ++i) {
        GrowableTable *t = &tables[i];
        U64 base = (U64)t->image.base;
        if (!t->id)
            slot = i;
        else if (t->id == *id || (start < base + t->image.size && end > base)) {
            unlock_tables();
            return 0xc000000d;
        }
    }
    if (slot == TABLE_LIMIT) {
        unlock_tables();
        return 0xc0000017;
    }
    if (!*id) *id = ++next_table;
    tables[slot] = (GrowableTable){*id, *img, capacity};
    if (slot == tables_used) ++tables_used;
    unlock_tables();
    return 0;
}

EXPORT U32 RtlAddGrowableFunctionTable(void **out, Function *entries, U32 count,
                                      U32 capacity, U64 start, U64 end) {
    const U32 invalid = 0xc000000d;
    if (!out || !entries || !capacity || count > capacity || capacity > (1u << 20) ||
        !start || end <= start || end - start > UINT32_MAX || end - start < 4)
        return invalid;
    Image img = {(Byte *)start, (U32)(end - start), entries, 0, 1, NULL, NULL};
    if (!valid_functions(&img, count)) return invalid;
    img.count = count;
    U64 id = 0;
    U32 status = add_table(&id, &img, capacity);
    if (!status) *out = (void *)id;
    return status;
}
// The low two bits distinguish the identifier from a table address. Windows
// calls back for every address in the range that has no static table.
EXPORT Byte RtlInstallFunctionTableCallback(U64 id, U64 start, U32 bytes, FindFunction find,
                                            void *context, const void *debugger_dll) {
    (void)debugger_dll; // only a debugger outside the process loads it
    if ((id & 3) != 3 || id <= UINT16_MAX || !start || !bytes || bytes > UINT32_MAX - 3 ||
        start > UINT64_MAX - bytes || !find)
        return 0;
    Image img = {(Byte *)start, bytes, NULL, 0, 1, find, context};
    return !add_table(&id, &img, 0);
}
EXPORT void RtlGrowFunctionTable(void *handle, U32 count) {
    if (!handle) return;
    lock_tables();
    for (unsigned i = 0; i < tables_used; ++i) {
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
    for (unsigned i = 0; i < tables_used; ++i)
        if (tables[i].id == (U64)handle) tables[i] = (GrowableTable){0};
    unlock_tables();
}

static int unwind_image(U64 pc, Image *img) {
    if (image_at(pc, img)) return 1;
    lock_tables();
    int found = 0;
    for (unsigned i = 0; i < tables_used; ++i) {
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

static Function *table_entry(const Image *img, U64 pc) {
    if (img->find) return img->find(pc, img->context);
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
// Linkers move cold parts of a function away from it. The entry of such a part
// names the entry of the function itself (RUNTIME_FUNCTION_INDIRECT).
static Function *lookup(const Image *img, U64 pc) {
    Function *f = table_entry(img, pc);
    return f && !img->dynamic && (f->unwind & 3) == 1 ? span(img, f->unwind - 1, sizeof *f) : f;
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

// A tail call leaves the function. A jump to one of its own cold parts, which
// name it in a chained record, does not.
static int leaves(const Image *img, const Function *f, U64 target) {
    U64 rva = target - (U64)img->base;
    if (rva >= f->begin && rva < f->end) return 0;
    const Function *other = rva < img->size ? lookup(img, target) : NULL;
    if (other == f) return 0;
    const Byte *head = other && !(other->unwind & 3) ? span(img, other->unwind, 4) : NULL;
    return !head || head[0] >> 3 != 4;
}
// The unwind data does not describe epilogues. Windows recognizes their fixed
// instruction forms: release the frame, pop registers, then return or jump.
// If only such instructions follow, carry them out. Returns 1 when done and
// 0 when `pc` is not in an epilogue.
static int epilogue(const Image *img, U64 pc, const Function *f, unsigned fp, unsigned flags, Context *ctx,
                    Stack stack, Nonvolatile *ptrs) {
    U64 rva = pc - (U64)img->base;
    const Function *part = rva >= f->begin && rva < f->end ? f : table_entry(img, pc);
    if (!part) return 0;
    const Byte *p = (const Byte *)pc, *end = img->base + part->end;
    U64 sp = ctx->reg[4], reg[16];
    void *home[16] = {0};
    int moved = 0;
    duplicate(reg, ctx->reg, sizeof reg);
#define LEFT(n) ((size_t)(end - p) >= (n))
    if (LEFT(4) && p[0] == 0x48 && p[1] == 0x83 && p[2] == 0xc4) { // add rsp, imm8
        sp += (U64)(int64_t)(int8_t)p[3];
        p += 4, moved = 1;
    } else if (LEFT(7) && p[0] == 0x48 && p[1] == 0x81 && p[2] == 0xc4) { // add rsp, imm32
        sp += (U64)(int64_t)(int32_t)read32(p + 3);
        p += 7, moved = 1;
    } else if (fp && LEFT(4) && (p[0] & 0xfe) == 0x48 && p[1] == 0x8d && (p[2] & 0x38) == 0x20 &&
               (unsigned)((p[0] & 1) << 3 | (p[2] & 7)) == fp && (p[2] & 7) != 4) { // lea rsp, [fp + disp]
        unsigned mod = p[2] >> 6;
        if (mod == 1) {
            sp = reg[fp] + (U64)(int64_t)(int8_t)p[3];
            p += 4;
        } else if (mod == 2 && LEFT(7)) {
            sp = reg[fp] + (U64)(int64_t)(int32_t)read32(p + 3);
            p += 7;
        } else {
            return 0;
        }
        moved = 1;
    }
    for (;;) {
        unsigned high = LEFT(2) && p[0] == 0x41 && (p[1] & 0xf8) == 0x58;
        if (!high && !(LEFT(1) && (p[0] & 0xf8) == 0x58)) break;
        unsigned r = (p[high] & 7) | high << 3;
        if (r == 4 || !in_stack(stack, sp, 8)) return 0;
        home[r] = (void *)sp;
        duplicate(&reg[r], (void *)sp, 8);
        sp += 8;
        p += 1 + high, moved = 1;
    }
    int ends = 0;
    if (LEFT(1) && (p[0] == 0xc3 || p[0] == 0xc2)) ends = 1;
    else if (LEFT(2) && p[0] == 0xf3 && p[1] == 0xc3) ends = 1;
    else if (LEFT(2) && p[0] == 0xeb) ends = leaves(img, f, (U64)p + 2 + (U64)(int64_t)(int8_t)p[1]);
    else if (LEFT(5) && p[0] == 0xe9) ends = leaves(img, f, (U64)p + 5 + (U64)(int64_t)(int32_t)read32(p + 1));
    // An indirect jump may also be a switch. The register form of a tail
    // call carries a REX.W prefix to tell them apart.
    else if (LEFT(6) && p[0] == 0xff && p[1] == 0x25) ends = 1;
    else if (LEFT(3) && (p[0] & 0xf8) == 0x48 && p[1] == 0xff && (p[2] & 0x38) == 0x20) ends = 1;
#undef LEFT
    if (!ends || (!moved && flags == 4 && p[0] != 0xc3 && p[0] != 0xc2 && p[0] != 0xf3) ||
        !in_stack(stack, sp, 8))
        return 0;
    U64 back;
    duplicate(&back, (void *)sp, 8);
    duplicate(ctx->reg, reg, sizeof reg);
    ctx->reg[4] = sp + 8;
    ctx->rip = back;
    for (unsigned i = 0; ptrs && i < 16; ++i)
        if (home[i]) ptrs->gpr[i] = home[i];
    return 1;
}

static int unwind_on(Stack stack, const Image *img, U64 pc, Function *f, Context *ctx, Landing *out,
                     Nonvolatile *ptrs) {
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
        if (!depth && offset >= head[1] && epilogue(img, pc, f, fp, flags, ctx, stack, ptrs))
            return 1;
        Byte *codes = head + 4;
        // Version 2 prefixes the prolog operations with UWOP_EPILOG slots.
        // The first carries a common size and an optional final epilog.
        // The rest are 12-bit distances back from EndAddress, or padding.
        // Complete epilogues have been carried out above. Never apply a full
        // prolog reversal to a stack that is partially restored.
        unsigned start = 0;
        if ((head[0] & 7) == 2 && n && (codes[1] & 15) == 6) {
            unsigned len = codes[0], last = codes[1] >> 4;
            U32 size = f->end - f->begin;
            int inside = !depth && offset < size;
            if (!len || len > size || last > 1 || (last && inside && offset >= size - len))
                return 0;
            unsigned found = last;
            start = 1;
            while (start < n && (codes[2 * start + 1] & 15) == 6) {
                Byte *op = codes + 2 * start++;
                unsigned distance = op[0] | ((op[1] >> 4) << 8);
                if (!distance)
                    break;
                if (distance < len || distance > size ||
                    (inside && offset >= size - distance && offset < size - distance + len))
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
        int interrupted = 0;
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
            case 10: { // PUSH_MACHFRAME, the frame of an interrupt or exception
                U64 at = ctx->reg[4] + (info ? 8 : 0);
                if (info > 1 || !in_stack(stack, at, 32))
                    return 0;
                duplicate(&ctx->rip, (void *)at, 8);
                duplicate(&ctx->reg[4], (void *)(at + 24), 8);
                interrupted = 1;
                break;
            }
            default:
                return 0; // unknown encodings
            }
            if (interrupted)
                break;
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
            // Page zero of an image is its header. Generated code may well
            // begin with the handler.
            if (!entry || (!read32(entry) && !img->dynamic) || !(out->handler = span(img, read32(entry), 1)))
                return 0;
            out->data = entry + 4;
            out->flags = flags;
        }
        return interrupted || pop64(ctx, stack, &ctx->rip);
    }
    return 0;
}
static int unwind(const Image *img, U64 pc, Function *f, Context *ctx, Landing *out, Nonvolatile *ptrs) {
    return unwind_on(user_stack(), img, pc, f, ctx, out, ptrs);
}

// Garbage collectors and profilers also walk the stack of another thread.
static Stack stack_at(U64 sp) {
    Stack own = user_stack();
    struct {
        U64 base, allocation;
        U32 initial, partition;
        U64 size;
        U32 state, protect, type, pad;
    } region;
    if (in_stack(own, sp, 8) || VirtualQuery((void *)sp, &region, sizeof region) != sizeof region ||
        region.state != 0x1000 || (region.protect & 0x100) || !(region.protect & 0xcc))
        return own;
    return (Stack){region.base, region.base + region.size};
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
    if (!unwind_on(stack_at(ctx->reg[4]), &img, pc, function, &next, &land, ptrs))
        return NULL;
    duplicate(ctx, &next, sizeof(next));
    *frame = land.frame;
    if (data)
        *data = land.flags & type ? land.data : NULL;
    return land.flags & type ? land.handler : NULL;
}
