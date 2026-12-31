// SPDX-License-Identifier: MIT
// PE32 processor groups and layouts of the register state, which language
// runtimes ask for while they start. processor64.c has those of PE32+.
#include "runtime.h"
#include "exception32.h"
u32 __stdcall GetCurrentProcess(void);
int __stdcall TerminateProcess(u32, u32);

// CONTEXT_EX and the header of the extended state follow the CONTEXT.
enum { I386 = 0x10000, FLOATING = 8, EXTENDED = 32, XSTATE = 0x10040, HEADER = 64, BASIC = 3 };
typedef struct { int offset; u32 length; } Chunk;
typedef struct { Chunk all, legacy, state; } ContextEx;
_Static_assert(sizeof(Context) == 716, "CONTEXT");

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

// GetThreadContext knows x87 and SSE. Programs that keep wider registers over
// a stopped thread must not count on them, so nothing else is offered here.
uint64_t WIN(GetEnabledXStateFeatures, 0) GetEnabledXStateFeatures(void) { return BASIC; }

int WIN(InitializeContext, 16) InitializeContext(void *buffer, u32 flags, Context **out, u32 *length) {
    if (!length || !(flags & I386)) return fail(87);
    const int extended = (flags & XSTATE) == XSTATE;
    const u32 room = *length, need = sizeof(Context) + 3 + (extended ? sizeof(ContextEx) + 63 + HEADER : 0);
    *length = need;
    if (!buffer || room < need) return fail(122);
    if (!out) return fail(87);
    Context *context = PTR((U(buffer) + 3) & ~3u);
    context->flags = flags;
    if (extended) {
        ContextEx *ex = (ContextEx *)(context + 1);
        u8 *state = PTR((U(ex + 1) + 63) & ~63u);
        ex->legacy = (Chunk){-(int)sizeof *context, sizeof *context};
        ex->state = (Chunk){(int)(state - (u8 *)ex), HEADER};
        ex->all = (Chunk){-(int)sizeof *context, (u32)(state + HEADER - (u8 *)context)};
        __builtin_memset(state, 0, HEADER);
    }
    *out = context;
    return 1;
}
int WIN(InitializeContext2, 24)
InitializeContext2(void *buffer, u32 flags, Context **out, u32 *length, uint64_t compaction) {
    (void)compaction; // of components that are not offered
    return InitializeContext(buffer, flags, out, length);
}
int WIN(SetXStateFeaturesMask, 12) SetXStateFeaturesMask(Context *context, uint64_t mask) {
    if (!context || mask & ~(uint64_t)BASIC) return fail(87);
    if (mask) context->flags |= I386 | FLOATING | EXTENDED;
    return 1;
}
int WIN(GetXStateFeaturesMask, 8) GetXStateFeaturesMask(const Context *context, uint64_t *mask) {
    if (!context || !mask) return fail(87);
    *mask = context->flags & EXTENDED ? BASIC : 0;
    return 1;
}
void *WIN(LocateXStateFeature, 12) LocateXStateFeature(Context *context, u32 id, u32 *length) {
    if (!context || id > 1) {
        SetLastError(87);
        return NULL;
    }
    // The areas of FXSAVE: eight x87 registers behind 32 bytes, then XMM.
    if (length) *length = id ? 128 : 160;
    return (u8 *)context->extended + (id ? 160 : 0);
}
int WIN(CopyContext, 12) CopyContext(Context *to, u32 flags, const Context *from) {
    static const struct { u32 flag, at, bytes; } fields[] = {
        {1, 180, 24}, {2, 156, 24}, {4, 140, 16}, {8, 28, 112}, {16, 4, 24}, {32, 204, 512},
    };
    if (!to || !from || !(flags & I386)) return fail(87);
    if ((flags & XSTATE) == XSTATE && (to->flags & XSTATE) != XSTATE) return fail(87);
    const u32 parts = flags & from->flags;
    for (u32 i = 0; i < sizeof fields / sizeof *fields; ++i)
        if (parts & fields[i].flag)
            __builtin_memcpy((u8 *)to + fields[i].at, (const u8 *)from + fields[i].at, fields[i].bytes);
    to->flags |= parts;
    return 1;
}

// All processors belong to group 0.
uint16_t WIN(GetActiveProcessorGroupCount, 0) GetActiveProcessorGroupCount(void) { return 1; }
uint16_t WIN(GetMaximumProcessorGroupCount, 0) GetMaximumProcessorGroupCount(void) { return 1; }

void WIN(RaiseFailFastException, 12) RaiseFailFastException(const u32 *record, const void *context, u32 flags) {
    (void)context, (void)flags;
    TerminateProcess(GetCurrentProcess(), record ? *record : 0xc0000602);
}
