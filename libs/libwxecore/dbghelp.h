// SPDX-License-Identifier: MIT
// DbgHelp callers serialize operations. This session reads only the current
// process's loaded PE exports and x64 unwind tables, never external symbols.
#pragma once
IMPORT void SetLastError(U32);
IMPORT int MultiByteToWideChar(U32, U32, const char *, int, uint16_t *, int);

static int sym_active;
static U32 sym_options;
static uint16_t sym_path[32768];

static int sym_fail(U32 error) {
    SetLastError(error);
    return 0;
}
static int sym_session(U64 process) {
    return (process == UINT64_MAX && sym_active) || sym_fail(6);
}
EXPORT U32 SymSetOptions(U32 options) { return sym_options = options; }
EXPORT U32 SymGetOptions(void) { return sym_options; }

// Names without decoration stay as they are. So do decorated C++ names, as on
// Windows if it cannot take one apart.
EXPORT U32 UnDecorateSymbolName(const char *name, char *out, U32 capacity, U32 flags) {
    (void)flags;
    if (!name || !out || !capacity) return (U32)sym_fail(87);
    U32 n = 0;
    while (n < capacity - 1 && name[n]) out[n] = name[n], ++n;
    out[n] = 0;
    return n;
}

EXPORT int SymInitialize(U64 process, const char *path, int invade) {
    (void)invade; // Modules are resolved on demand against the live loader.
    if (process != UINT64_MAX)
        return sym_fail(6);
    if (sym_active)
        return sym_fail(87);
    sym_path[0] = 0;
    if (path && !MultiByteToWideChar(0, 0, path, -1, sym_path, 32768))
        return 0;
    sym_active = 1;
    return 1;
}
EXPORT int SymCleanup(U64 process) {
    if (!sym_session(process))
        return 0;
    sym_active = 0;
    sym_path[0] = 0;
    return 1;
}
EXPORT int SymSetSearchPathW(U64 process, const uint16_t *path) {
    if (!sym_session(process))
        return 0;
    if (!path)
        return sym_fail(87);
    U32 n = 0;
    while (n < 32768 && path[n])
        n++;
    if (n == 32768)
        return sym_fail(206);
    duplicate(sym_path, path, (n + 1) * 2);
    return 1;
}
EXPORT int SymGetSearchPathW(U64 process, uint16_t *path, U32 capacity) {
    if (!sym_session(process))
        return 0;
    U32 n = 0;
    while (sym_path[n])
        n++;
    if (!path || capacity <= n)
        return sym_fail(122);
    duplicate(path, sym_path, (n + 1) * 2);
    return 1;
}
EXPORT U64 SymGetModuleBase64(U64 process, U64 pc) {
    if (!sym_session(process))
        return 0;
    void *base = RtlPcToFileHeader((const void *)pc, NULL);
    if (!base)
        sym_fail(126);
    return (U64)base;
}
EXPORT Function *SymFunctionTableAccess64(U64 process, U64 pc) {
    U64 base;
    return sym_session(process) ? RtlLookupFunctionEntry(pc, &base, NULL) : NULL;
}
EXPORT int SymGetLineFromAddr64(U64 process, U64 pc, U32 *distance, void *line) {
    // PE exports do not include source records.
    (void)pc;
    (void)distance;
    (void)line;
    return sym_session(process) && sym_fail(1168);
}

typedef struct {
    U32 size, type;
    U64 reserved[2];
    U32 index, bytes;
    U64 module;
    U32 flags;
    U64 value, address;
    U32 reg, scope, tag, length, capacity;
    char name[1];
} WxeSymbol;
_Static_assert(offsetof(WxeSymbol, name) == 84 && sizeof(WxeSymbol) == 88, "SYMBOL_INFO");

EXPORT int SymFromAddr(U64 process, U64 pc, U64 *distance, WxeSymbol *symbol) {
    if (!sym_session(process))
        return 0;
    if (!symbol || symbol->size != sizeof *symbol || !symbol->capacity)
        return sym_fail(87);
    Image img;
    if (!image_at(pc, &img))
        return sym_fail(126);
    const Byte *opt = img.base + read32(img.base + 60) + 24;
    U32 rva = read32(opt + 112), size = read32(opt + 116);
    const Byte *exports = span(&img, rva, size);
    if (!read32(opt + 108) || !rva || size < 40 || !exports)
        return sym_fail(1168);
    U32 functions = read32(exports + 20), names = read32(exports + 24);
    const Byte *entries = span(&img, read32(exports + 28), 4ull * functions);
    const Byte *strings = span(&img, read32(exports + 32), 4ull * names);
    const Byte *indices = span(&img, read32(exports + 36), 2ull * names);
    if (!entries || !strings || !indices || names > 1048576)
        return sym_fail(13);
    U32 best = 0, name = 0, index = 0;
    for (U32 i = 0; i < names; i++) {
        U32 slot = indices[i * 2] | indices[i * 2 + 1] << 8;
        if (slot >= functions)
            continue;
        U32 addr = read32(entries + 4 * slot);
        if (addr > best && addr <= pc - (U64)img.base && addr - rva >= size) {
            best = addr;
            name = read32(strings + 4 * i);
            index = slot;
        }
    }
    if (!best || !name || name >= img.size)
        return sym_fail(1168);
    U32 n = 0;
    while (n < img.size - name && n < 65536 && img.base[name + n])
        n++;
    if (!n || n == img.size - name || n == 65536)
        return sym_fail(13);
    if (n >= symbol->capacity)
        return sym_fail(122);
    clear(&symbol->type, offsetof(WxeSymbol, capacity) - offsetof(WxeSymbol, type));
    symbol->module = (U64)img.base;
    symbol->address = symbol->module + best;
    symbol->index = index + read32(exports + 16);
    symbol->tag = 10; // SymTagPublicSymbol
    symbol->flags = 0x200; // SYMFLAG_EXPORT
    symbol->length = n;
    duplicate(symbol->name, img.base + name, n + 1);
    if (distance)
        *distance = pc - symbol->address;
    return 1;
}

typedef struct {
    U64 offset;
    uint16_t segment, pad;
    U32 mode;
} WxeAddress64;
typedef struct {
    WxeAddress64 pc, ret, frame, stack, store;
    Function *function;
    U64 parameters[4];
    U32 far, walking; // Virtual: set by the first call
} WxeFrame64;
_Static_assert(offsetof(WxeFrame64, walking) == 124, "STACKFRAME64");

EXPORT int StackWalk64(U32 machine, U64 process, U64 thread, WxeFrame64 *frame,
                       Context *ctx, void *read, void *table, void *module, void *translate) {
    if (!sym_session(process))
        return 0;
    if (machine != 0x8664 || thread != UINT64_MAX - 1 || read || translate ||
        (table && table != (void *)SymFunctionTableAccess64) ||
        (module && module != (void *)SymGetModuleBase64))
        return sym_fail(50);
    if (!frame || !ctx || frame->pc.mode != 3 || frame->stack.mode != 3)
        return sym_fail(87);
    Context next;
    duplicate(&next, ctx, sizeof next);
    next.rip = frame->pc.offset;
    next.reg[4] = frame->stack.offset;
    next.reg[5] = frame->frame.offset;
    Image image;
    Landing land;
    // The first call describes the frame it was given. Each further one goes
    // to its caller.
    if (!frame->walking) {
        frame->walking = 1;
        frame->function = SymFunctionTableAccess64(process, next.rip);
        frame->ret.mode = 3;
        frame->ret.offset = unwind_image(next.rip, &image) &&
            unwind(&image, next.rip, frame->function, &next, &land, NULL) ? next.rip : 0;
        return 1;
    }
    if (!unwind_image(next.rip, &image) ||
        !unwind(&image, next.rip, lookup(&image, next.rip), &next, &land, NULL) ||
        !next.rip || next.reg[4] <= frame->stack.offset)
        return 0;
    duplicate(ctx, &next, sizeof next);
    frame->pc.offset = next.rip;
    frame->frame.offset = next.reg[5];
    frame->stack.offset = next.reg[4];
    frame->function = SymFunctionTableAccess64(process, next.rip);
    frame->ret.mode = 3;
    frame->ret.offset = unwind_image(next.rip, &image) &&
        unwind(&image, next.rip, frame->function, &next, &land, NULL) ? next.rip : 0;
    return 1;
}
