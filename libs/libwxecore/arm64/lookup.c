// SPDX-License-Identifier: MIT
// Native ARM64 .pdata discovery. The WXE VirtualQuery service supplies the
// actual allocation base, including relocated DLLs and private JIT mappings.
#include "seh.h"
#define EXPORT __declspec(dllexport)
#define TABLES 64

typedef struct {
    U64 base, allocation;
    U32 initial, partition;
    U64 size;
    U32 state, protect, type, pad;
} Region;
extern U64 WxeVirtualQuery(U64, Region *, U64);

static int query(U64 at, Region *r, int exec) {
    return at && WxeVirtualQuery(at, r, sizeof *r) == sizeof *r &&
        r->state == 0x1000 && !(r->protect & 0x100) &&
        (r->protect & (exec ? 0xf0 : 0xee)) &&
        at >= r->base && at - r->base < r->size && r->base + r->size > r->base;
}

static int access(U64 at, U64 bytes, int exec) {
    if (!bytes || at + bytes < at) return 0;
    while (bytes) {
        Region r;
        if (!query(at, &r, exec)) return 0;
        U64 n = r.size - (at - r.base);
        if (n >= bytes) return 1;
        bytes -= n;
        at += n;
    }
    return 1;
}

int wxe_readable(U64 at, U64 bytes) { return access(at, bytes, 0); }

int wxe_executable(U64 pc) {
    return !(pc & 3) && access(pc, 4, 1);
}

int wxe_span(const Image *img, U64 address, U64 length, int exec) {
    U64 offset = address - img->base;
    return offset < img->size && length <= img->size - offset &&
           (!exec || !(address & 3)) && access(address, length, exec);
}

Bounds wxe_stack(void) {
    U64 *teb;
    __asm__ volatile("mov %0, x18" : "=r"(teb));
    return (Bounds){teb[2], teb[1]};
}

static U32 word(const U8 *p) {
    return p[0] | p[1] << 8 | p[2] << 16 | (U32)p[3] << 24;
}

static int mapped_image(U64 pc, Image *img, int code) {
    Region r;
    if (!query(pc, &r, code) || r.type != 0x1000000 || !r.allocation) return 0;
    const U8 *p = (const U8 *)r.allocation;
    if (!access((U64)p, 64, 0) || p[0] != 'M' || p[1] != 'Z') return 0;
    U32 off = word(p + 60);
    if (off < 64 || off > (1u << 20) || !access((U64)p + off, 168, 0)) return 0;
    const U8 *nt = p + off;
    const U8 *opt = nt + 24;
    if (word(nt) != 0x4550 || (word(nt + 4) & 65535) != 0xaa64 ||
        (word(nt + 20) & 65535) < 144 || (word(opt) & 65535) != 0x20b) return 0;
    U32 size = word(opt + 56);
    if (size < off + 168 || pc - r.allocation >= size || r.allocation + size < r.allocation) return 0;
    *img = (Image){r.allocation, size, 0, 0};
    if (word(opt + 108) < 4 || !word(opt + 140)) return 1;
    U32 rva = word(opt + 136), bytes = word(opt + 140);
    if (!rva || (rva & 3) || bytes % sizeof(Function) || bytes > (16u << 20) ||
        !wxe_span(img, img->base + rva, bytes, 0)) return 0;
    img->table = (Function *)(img->base + rva);
    img->count = bytes / sizeof(Function);
    return 1;
}

int wxe_image(U64 pc, Image *img) { return mapped_image(pc, img, 1); }
int wxe_data_image(U64 data, Image *img) { return mapped_image(data, img, 0); }

// Check every metadata page before the decoder receives its bounded slice.
// Extended headers cap the number of epilog scopes and code words.
static int metadata(const Image *img, const Function *f) {
    if (f->data & 3) return (f->data & 3) != 3;
    U64 at = img->base + f->data;
    if (!f->data || !wxe_span(img, at, 4, 0)) return 0;
    U32 h = word((const U8 *)at), epilogs = h >> 22 & 31, codes = h >> 27;
    U32 words = 1;
    if (!(epilogs | codes)) {
        if (!wxe_span(img, at, 8, 0)) return 0;
        U32 ex = word((const U8 *)at + 4);
        epilogs = ex & 65535;
        codes = ex >> 16 & 255;
        words++;
    }
    if (!(h & (1u << 21))) words += epilogs;
    return wxe_span(img, at, 4ULL * (words + codes + ((h >> 20) & 1)), 0);
}

typedef struct { Image image; U32 capacity; U64 id; } Registration;
static Registration registered[TABLES];
static U64 next_id;
static unsigned char busy;
static void lock(void) {
    while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE)) __asm__ volatile("yield");
}
static void unlock(void) { __atomic_clear(&busy, __ATOMIC_RELEASE); }

// A JIT can register a code range before all its pages are committed.
// Check the metadata now and require an executable PC at lookup time.
static int valid_table(const Image *img, U32 start, int executable) {
    if (img->count && !access((U64)img->table, img->count * sizeof(Function), 0)) return 0;
    U64 last = 0;
    for (U32 i = start; i < img->count; i++) {
        Function f = img->table[i];
        if (f.begin < last || (f.begin & 3) || !metadata(img, &f)) return 0;
        U32 n = wxe_length((const U8 *)img->base, img->size, &f);
        last = (U64)f.begin + n;
        if (!n || last > img->size) return 0;
        if (executable && !wxe_span(img, img->base + f.begin, n, 1)) return 0;
    }
    return 1;
}

static U32 add_table(U64 *id, Image image, U32 capacity) {
    if (!image.base || (image.base & 3) || !image.table || ((U64)image.table & 3) ||
        image.base + image.size < image.base || !valid_table(&image, 0, !id)) return 0xc000000d;
    lock();
    int index = -1;
    for (int i = 0; i < TABLES; i++) {
        if (registered[i].image.table == image.table) { unlock(); return 0xc000000d; }
        if (!registered[i].image.table) index = i;
    }
    if (index >= 0) {
        U64 key = id ? ++next_id : 0;
        registered[index] = (Registration){image, capacity, key};
        if (id) *id = key;
    }
    unlock();
    return index >= 0 ? 0 : 0xc0000017;
}

EXPORT U8 RtlAddFunctionTable(Function *fn, U32 count, U64 base) {
    return count && count <= 65536 && !add_table(0, (Image){base, 0xffffffffu, fn, count}, count);
}

EXPORT U32 RtlAddGrowableFunctionTable(void **out, Function *fn, U32 count, U32 capacity,
                                       U64 base, U64 end) {
    if (!out || !capacity || capacity > (1u << 20) || count > capacity ||
        end <= base || end - base < 4 || end - base > 0xffffffffu) return 0xc000000d;
    U64 id;
    U32 status = add_table(&id, (Image){base, (U32)(end - base), fn, count}, capacity);
    if (!status) *out = (void *)id;
    return status;
}

EXPORT void RtlGrowFunctionTable(void *handle, U32 count) {
    if (!handle) return;
    lock();
    for (int i = 0; i < TABLES; ++i) {
        Registration *r = registered + i;
        if (r->id != (U64)handle) continue;
        if (count > r->image.count && count <= r->capacity) {
            Image grown = r->image;
            grown.count = count;
            // Only the appended suffix and its boundary can be new.
            U32 start = r->image.count ? r->image.count - 1 : 0;
            if (valid_table(&grown, start, 0)) r->image.count = count;
        }
        break;
    }
    unlock();
}

static U8 remove_table(Function *fn, U64 id) {
    lock();
    for (int i = 0; i < TABLES; i++) {
        if (registered[i].id == id && (id || registered[i].image.table == fn)) {
            registered[i] = (Registration){0};
            unlock();
            return 1;
        }
    }
    unlock();
    return 0;
}

EXPORT U8 RtlDeleteFunctionTable(Function *fn) { return fn && remove_table(fn, 0); }
EXPORT void RtlDeleteGrowableFunctionTable(void *handle) {
    if (handle) remove_table(0, (U64)handle);
}

// A malformed record must never turn into the LR-only leaf fallback.
static int search(U64 pc, Frame *frame) {
    Image *img = &frame->image;
    U64 rva = pc - img->base;
    U32 lo = 0, hi = img->count;
    while (lo < hi) {
        U32 i = lo + (hi - lo) / 2;
        if (img->table[i].begin <= rva) lo = i + 1;
        else hi = i;
    }
    if (!lo) return 0;
    Function *fn = img->table + lo - 1;
    if ((fn->begin & 3) || !metadata(img, fn)) return -1;
    U32 n = wxe_length((const U8 *)img->base, img->size, fn);
    if (!n || fn->begin >= img->size || n > img->size - fn->begin) return -1;
    if (rva - fn->begin >= n) return 0;
    frame->fn = fn;
    return 1;
}

static int lookup(U64 pc, Frame *frame) {
    *frame = (Frame){0};
    Region region;
    if ((pc & 3) || !query(pc, &region, 1)) return -1;
    if (region.type == 0x1000000)
        return wxe_image(pc, &frame->image) ? search(pc, frame) : -1;
    for (int i = 0; i < TABLES; i++) {
        lock();
        Image img = registered[i].image;
        unlock();
        if (!img.count || pc - img.base >= img.size) continue;
        if (!access((U64)img.table, img.count * sizeof(Function), 0)) return -1;
        frame->image = img;
        int result = search(pc, frame);
        if (result) return result;
    }
    return 0;
}

EXPORT Function *RtlLookupFunctionEntry(U64 pc, U64 *base, void *history) {
    (void)history;
    Frame f;
    if (lookup(pc, &f) != 1) return 0;
    if (base) *base = f.image.base;
    return f.fn;
}

int wxe_step(U64 pc, Context *ctx, Frame *frame, Pointers *ptrs) {
    Bounds stack = wxe_stack();
    if (ctx->sp < stack.low || ctx->sp > stack.high || (ctx->sp & 15)) return 0;
    int result = lookup(pc, frame);
    if (result < 0) return 0;
    if (!result) {
        if (ctx->x[30] == ctx->pc) return 0;
        frame->result.frame = ctx->sp;
        ctx->pc = ctx->x[30];
        ctx->flags |= 0x20000000u;
        return 1;
    }
    const Image *img = &frame->image;
    if (!wxe_unwind((const U8 *)img->base, img->size, (U32)(pc - img->base), frame->fn,
                    ctx, stack, ptrs, &frame->result)) return 0;
    U32 handler = frame->result.handler;
    return !handler || wxe_span(img, img->base + handler, 4, 1);
}

EXPORT void *RtlVirtualUnwind(U32 type, U64 base, U64 pc, Function *fn, Context *ctx,
                             void **data, U64 *establisher, Pointers *ptrs) {
    (void)type;
    if (data) *data = 0;
    if (establisher) *establisher = 0;
    if (!ctx) return 0;
    Context next = *ctx;
    Frame f;
    Pointers saved;
    if (ptrs) saved = *ptrs;
    if (!wxe_step(pc, &next, &f, ptrs ? &saved : 0) || f.fn != fn ||
        (fn && base != f.image.base)) return 0;
    if (ptrs) *ptrs = saved;
    *ctx = next;
    if (establisher) *establisher = f.result.frame;
    if (data) *data = (void *)f.result.data;
    return f.result.handler ? (void *)(base + f.result.handler) : 0;
}

EXPORT U64 RtlPcToFileHeader(U64 pc, U64 *out) {
    Image image;
    U64 base = wxe_data_image(pc, &image) ? image.base : 0;
    if (out) *out = base;
    return base;
}

extern const U8 *RtlGetCurrentPeb(void);
#include "version_arm.h"
EXPORT U32 RtlGetVersion(U32 *out) {
    if (!out || (*out != 276 && *out != 284)) return 0xc000000d;
    fill_version(out, 276);
    return 0;
}

// Same release-build marker and PEB fields as the PE32+ version profile.
EXPORT void RtlGetNtVersionNumbers(U32 *major, U32 *minor, U32 *build) {
    U32 version[69] = {sizeof version};
    fill_version(version, sizeof version);
    if (major) *major = version[1];
    if (minor) *minor = version[2];
    if (build) *build = version[3] | 0xf0000000u;
}

// Walk return addresses without invoking language handlers. CaptureContext
// starts in this routine, so the first step yields our caller's return PC.
extern void RtlCaptureContext(Context *);
EXPORT U16 RtlCaptureStackBackTrace(U32 skip, U32 count, void **frames, U32 *hash) {
    U32 used = 0, sum = 0;
    if (frames && count) {
        Context cursor;
        RtlCaptureContext(&cursor);
        while (used < count && used < 65535 && cursor.pc >= 4) {
            U64 previous = cursor.sp;
            Frame frame;
            // A return PC may already point into the caller's epilogue.
            if (!wxe_step(cursor.pc - 4, &cursor, &frame, 0) ||
                cursor.sp <= previous || !cursor.pc) break;
            if (skip) {
                --skip;
                continue;
            }
            frames[used++] = (void *)cursor.pc;
            sum += (U32)cursor.pc;
        }
    }
    if (hash) *hash = sum;
    return (U16)used;
}
