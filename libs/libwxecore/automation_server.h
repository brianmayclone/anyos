// SPDX-License-Identifier: MIT
#pragma once
#include "win32/automation.h"
#include "automation_wire.h"

enum { LOCAL_QUERY = 1, LOCAL_INVOKE = 2, LOCAL_CAP = 16384, LOCAL_NO_IID = 0x80004002 };
typedef struct { u32 size, operation; Guid iid; u8 payload[]; } LocalQuery;
typedef struct { u32 size, status; u8 payload[]; } LocalResult;
typedef struct {
    Object *obj;
    Guid iid;
    WxeInterface shape;
} AutomationServer;

static u32 shape_bytes(const WxeInterface *shape) {
    return offsetof(WxeInterface, methods) + shape->count * sizeof(WxeMethod);
}

static u32 automation_invoke(Object *o, const WxeMethod *m, uintptr_t *a) {
    typedef uintptr_t Word;
#ifdef _WIN64
    // Win64 passes by-value floats in XMM registers. This dispatcher
    // handles only integer and pointer slots.
    for (unsigned i = 0; i < m->count; ++i)
        if (m->args[i].vt == 4 && !m->args[i].pointers) return NOT_IMPL;
#endif
    void *fn = ((void *const *)o->vt)[m->slot];
    if (!fn) return NOT_IMPL;
    switch (m->words) {
    case 0: return ((u32 (API *)(Object *))fn)(o);
    case 1: return ((u32 (API *)(Object *,Word))fn)(o,a[0]);
    case 2: return ((u32 (API *)(Object *,Word,Word))fn)(o,a[0],a[1]);
    case 3: return ((u32 (API *)(Object *,Word,Word,Word))fn)(o,a[0],a[1],a[2]);
    case 4: return ((u32 (API *)(Object *,Word,Word,Word,Word))fn)(o,a[0],a[1],a[2],a[3]);
    case 5: return ((u32 (API *)(Object *,Word,Word,Word,Word,Word))fn)(o,a[0],a[1],a[2],a[3],a[4]);
    case 6: return ((u32 (API *)(Object *,Word,Word,Word,Word,Word,Word))fn)(o,a[0],a[1],a[2],a[3],a[4],a[5]);
    case 7: return ((u32 (API *)(Object *,Word,Word,Word,Word,Word,Word,Word))fn)(o,a[0],a[1],a[2],a[3],a[4],a[5],a[6]);
    case 8: return ((u32 (API *)(Object *,Word,Word,Word,Word,Word,Word,Word,Word))fn)(o,a[0],a[1],a[2],a[3],a[4],a[5],a[6],a[7]);
    default: return INVALID_ARG;
    }
}
#include "automation_late.h"
