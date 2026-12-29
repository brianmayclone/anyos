// SPDX-License-Identifier: MIT
// What the dispatcher and the language handlers of PE32 code share.
#pragma once
#include "runtime.h"

typedef struct {
    u32 code, flags, nested, address, count, args[15];
} Record;
typedef struct {
    u32 flags, debug[6], fp[28], gs, fs, es, ds, edi, esi, ebx, edx, ecx, eax;
    u32 ebp, eip, cs, eflags, esp, ss, extended[128];
} Context;
_Static_assert(sizeof(Context) == 716 && offsetof(Context, eip) == 184, "i386 CONTEXT");
typedef struct {
    Record *record;
    Context *context;
} Pointers;

void wxe_read_fp(Context *out, const u8 *fx);
void wxe_write_fp(u8 *fx, const Context *in);

typedef struct Frame Frame;
typedef int(__cdecl *Handler)(Record *, Frame *, Context *, void *);
struct Frame {
    Frame *outer;
    Handler handler;
};

extern u32 __stdcall RtlUnwind(void *, void *, void *, u32);
// Runs a filter or cleanup funclet with the EBP of its function.
int __cdecl wxe_seh_call(u32 entry, u32 base, Pointers *info);
