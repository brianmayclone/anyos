// SPDX-License-Identifier: MIT
// PE32+ processor groups, NUMA, register state layouts and other services
// that language runtimes ask for while they start.
#include "dispatcher.h"
#define EXPORT __declspec(dllexport)
typedef uint8_t u8;
typedef uint64_t u64;
DISPATCH_IMPORT int *_errno(void);
DISPATCH_IMPORT void *VirtualAlloc(void *, size_t, u32, u32);
DISPATCH_IMPORT int VirtualProtect(void *, size_t, u32, u32 *);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
void *VirtualAllocEx(uintptr_t, void *, size_t, u32, u32);
uintptr_t SetThreadAffinityMask(uintptr_t, uintptr_t);
u32 GetThreadId(uintptr_t);
u32 GetCurrentProcessorNumber(void);
u32 GetActiveProcessorCount(u16);
u32 SetErrorMode(u32);
u32 GetErrorMode(void);
int GetProcessAffinityMask(uintptr_t, uintptr_t *, uintptr_t *);
DISPATCH_IMPORT void AcquireSRWLockExclusive(void *);
DISPATCH_IMPORT void ReleaseSRWLockExclusive(void *);
DISPATCH_IMPORT int TerminateProcess(uintptr_t, u32);
uintptr_t CreateNamedPipeW(const u16 *, u32, u32, u32, u32, u32, u32, const void *);

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

// CONTEXT with optional extended state. CONTEXT_EX follows the 1232 bytes of
// the fixed part and locates the XSAVE header and the components behind it.
enum { CONTEXT_SIZE = 1232, LEGACY = 512, HEADER = 64, AMD64 = 0x100000, XSTATE = 0x100040 };
typedef struct {
    int offset;
    u32 length;
} Chunk;
typedef struct {
    Chunk all, legacy, state;
    u64 padding;
} ContextEx;
typedef struct {
    u64 mask, compaction, reserved[6];
} StateHeader;

static void cpuid(u32 leaf, u32 sub, u32 out[4]) {
    __asm__ volatile("cpuid" : "=a"(out[0]), "=b"(out[1]), "=c"(out[2]), "=d"(out[3]) : "a"(leaf), "c"(sub));
}
// x87, SSE, AVX and the three AVX-512 components. The kernel saves these for
// each thread. Reading them from another thread is not implemented yet.
EXPORT u64 GetEnabledXStateFeatures(void) {
    u32 r[4];
    cpuid(1, 0, r);
    if (!(r[2] >> 27 & 1)) return 3;
    u32 low, high;
    __asm__ volatile("xgetbv" : "=a"(low), "=d"(high) : "c"(0));
    return low & 0xe7;
}
static u32 component(u32 id, u32 *offset) {
    u32 r[4];
    cpuid(13, id, r);
    *offset = r[1];
    return r[0];
}
static u32 state_size(u64 features) {
    u32 end = LEGACY + HEADER;
    for (u32 id = 2; id < 8; ++id) {
        u32 offset, size;
        if (!(features >> id & 1)) continue;
        size = component(id, &offset);
        if (offset + size > end) end = offset + size;
    }
    return end - LEGACY;
}
static u32 *flags_of(void *context) { return (u32 *)((u8 *)context + 48); }
static ContextEx *extension(void *context) { return (ContextEx *)((u8 *)context + CONTEXT_SIZE); }
static StateHeader *header(void *context) {
    return (StateHeader *)((u8 *)extension(context) + extension(context)->state.offset);
}

static int initialize(void *buffer, u32 flags, void **out, u32 *length, u64 features) {
    if (!length || !(flags & AMD64)) return fail(87);
    int extended = (flags & XSTATE) == XSTATE;
    u32 need = CONTEXT_SIZE + 15;
    // The header is aligned to 64 bytes.
    if (extended) need += sizeof(ContextEx) + 63 + state_size(features);
    u32 room = *length;
    *length = need;
    if (!buffer || room < need) return fail(122);
    if (!out) return fail(87);
    u8 *context = (u8 *)(((uintptr_t)buffer + 15) & ~(uintptr_t)15);
    *flags_of(context) = flags;
    if (extended) {
        ContextEx *ex = extension(context);
        u8 *state = (u8 *)(((uintptr_t)(ex + 1) + 63) & ~(uintptr_t)63);
        u32 size = state_size(features);
        ex->legacy = (Chunk){-CONTEXT_SIZE, CONTEXT_SIZE};
        ex->state = (Chunk){(int)(state - (u8 *)ex), size};
        ex->all = (Chunk){-CONTEXT_SIZE, (u32)(state + size - context)};
        ex->padding = 0;
        for (u32 i = 0; i < size; ++i) state[i] = 0;
    }
    *out = context;
    return 1;
}
EXPORT int InitializeContext(void *buffer, u32 flags, void **out, u32 *length) {
    return initialize(buffer, flags, out, length, GetEnabledXStateFeatures());
}
EXPORT int InitializeContext2(void *buffer, u32 flags, void **out, u32 *length, u64 compaction) {
    return initialize(buffer, flags, out, length, GetEnabledXStateFeatures() & compaction);
}
EXPORT int SetXStateFeaturesMask(void *context, u64 mask) {
    if (!context || (mask & ~GetEnabledXStateFeatures())) return fail(87);
    u32 *flags = flags_of(context);
    if (mask & 3) *flags |= AMD64 | 8;
    if ((*flags & XSTATE) != XSTATE) return mask & ~3ull ? fail(87) : 1;
    header(context)->mask = mask & ~3ull;
    return 1;
}
EXPORT int GetXStateFeaturesMask(void *context, u64 *mask) {
    if (!context || !mask) return fail(87);
    u32 flags = *flags_of(context);
    *mask = (flags & 8 ? 3 : 0) | ((flags & XSTATE) == XSTATE ? header(context)->mask : 0);
    return 1;
}
EXPORT void *LocateXStateFeature(void *context, u32 id, u32 *length) {
    if (!context || id > 63 || !(GetEnabledXStateFeatures() >> id & 1)) {
        SetLastError(87);
        return 0;
    }
    if (id < 2) {
        if (length) *length = id ? 256 : 160;
        return (u8 *)context + 256 + (id ? 160 : 0);
    }
    u32 offset, size = component(id, &offset);
    if ((*flags_of(context) & XSTATE) != XSTATE ||
        offset + size > LEGACY + extension(context)->state.length) {
        SetLastError(87);
        return 0;
    }
    if (length) *length = size;
    return (u8 *)header(context) - LEGACY + offset;
}
static void copy(void *to, const void *from, u32 bytes) {
    __asm__ volatile("rep movsb" : "+D"(to), "+S"(from), "+c"((u64){bytes}) : : "memory");
}
EXPORT int CopyContext(void *to, u32 flags, void *from) {
    if (!to || !from || !(flags & AMD64)) return fail(87);
    u32 parts = flags & *flags_of(from);
    if (~*flags_of(to) & flags & XSTATE) return fail(87);
    static const struct { u8 flag; u16 at, bytes; } fields[] = {
        {1, 56, 2}, {1, 66, 2}, {1, 68, 4}, {1, 152, 8}, {1, 248, 8},   // control
        {2, 120, 32}, {2, 160, 88},                                     // integer
        {4, 58, 8},                                                     // segments
        {8, 52, 4}, {8, 256, 512},                                      // floating point
        {16, 72, 48},                                                   // debug registers
    };
    for (u32 i = 0; i < sizeof fields / sizeof *fields; ++i)
        if (parts & fields[i].flag) copy((u8 *)to + fields[i].at, (u8 *)from + fields[i].at, fields[i].bytes);
    if ((parts & XSTATE) == XSTATE) {
        u64 mask = header(from)->mask;
        header(to)->mask = 0;
        for (u32 id = 2; id < 8; ++id) {
            u32 size;
            if (!(mask >> id & 1)) continue;
            void *target = LocateXStateFeature(to, id, &size), *source = LocateXStateFeature(from, id, 0);
            if (!target || !source) continue;
            copy(target, source, size);
            header(to)->mask |= 1ull << id;
        }
    }
    *flags_of(to) |= parts;
    return 1;
}

EXPORT void RaiseFailFastException(const u32 *record, const void *context, u32 flags) {
    (void)context, (void)flags;
    TerminateProcess(UINTPTR_MAX, record ? *record : 0xc0000602);
}
EXPORT uintptr_t CreateNamedPipeA(const char *name, u32 open, u32 mode, u32 count, u32 out, u32 in, u32 timeout,
                                  const void *attributes) {
    u16 wide[260];
    if (!name || !MultiByteToWideChar(0, 0, name, -1, wide, 260)) {
        fail(name ? 206 : 87);
        return UINTPTR_MAX;
    }
    return CreateNamedPipeW(wide, open, mode, count, out, in, timeout, attributes);
}

// CRT helpers without a counterpart in the PE32+ runtime so far
EXPORT int iswascii(u16 c) { return c < 128; }
EXPORT int iswupper(u16 c) { return c >= 'A' && c <= 'Z'; }
EXPORT char *strtok_s(char *text, const char *separators, char **cursor) {
    if (!separators || !cursor || (!text && !*cursor)) {
        *_errno() = 22;
        return 0;
    }
    u32 set[8] = {0};
    for (const u8 *s = (const u8 *)separators; *s; ++s) set[*s / 32] |= 1u << *s % 32;
    u8 *at = (u8 *)(text ? text : *cursor);
    while (*at && set[*at / 32] >> *at % 32 & 1) ++at;
    char *first = (char *)at;
    while (*at && !(set[*at / 32] >> *at % 32 & 1)) ++at;
    if (*at) *at++ = 0;
    *cursor = (char *)at;
    return *first ? first : 0;
}
static int new_mode;
EXPORT int _set_new_mode(int mode) {
    if (mode & ~1) {
        *_errno() = 22;
        return -1;
    }
    return __atomic_exchange_n(&new_mode, mode, __ATOMIC_SEQ_CST);
}
EXPORT int _query_new_mode(void) { return new_mode; }
// No new handler can be installed. An allocation that failed stays failed.
EXPORT int _callnewh(size_t size) {
    (void)size;
    return 0;
}
EXPORT void _c_exit(void) {}
EXPORT void __setusermatherr(void *handler) { (void)handler; }
EXPORT int _seh_filter_exe(u32 code, void *info) {
    (void)code, (void)info;
    return 0; // EXCEPTION_CONTINUE_SEARCH
}
EXPORT int _seh_filter_dll(u32 code, void *info) { return _seh_filter_exe(code, info); }
EXPORT __declspec(noreturn) void _invoke_watson(const u16 *expression, const u16 *function, const u16 *file,
                                                u32 line, uintptr_t reserved) {
    (void)expression, (void)function, (void)file, (void)line, (void)reserved;
    for (;;) TerminateProcess(UINTPTR_MAX, 0xc0000417); // STATUS_INVALID_CRUNTIME_PARAMETER
}
EXPORT void _invalid_parameter_noinfo(void) { _invoke_watson(0, 0, 0, 0, 0); }
EXPORT int _flushall(void) { return 0; } // streams write through
DISPATCH_IMPORT int DeleteFileW(const u16 *);
DISPATCH_IMPORT int MoveFileExW(const u16 *, const u16 *, u32);
DISPATCH_IMPORT u32 GetLastError(void);
static int file_result(int done) {
    if (done) return 0;
    u32 e = GetLastError();
    *_errno() = e == 2 || e == 3 ? 2 : e == 80 || e == 183 ? 17 : 13;
    return -1;
}
EXPORT int _wremove(const u16 *path) { return file_result(DeleteFileW(path)); }
EXPORT int _wrename(const u16 *from, const u16 *to) { return file_result(MoveFileExW(from, to, 2)); }
int strerror_s(char *, size_t, int);
static int wide_error(u16 *out, size_t room, int error) {
    char text[96];
    if (!out || !room) return *_errno() = 22;
    strerror_s(text, sizeof text, error);
    size_t i = 0;
    for (; i + 1 < room && text[i]; ++i) out[i] = (u8)text[i];
    out[i] = 0;
    return 0;
}
EXPORT int _wcserror_s(u16 *out, size_t room, int error) { return wide_error(out, room, error); }
