// SPDX-License-Identifier: MIT
// Language-specific part of the ARM64 dispatcher. Match and copy the
// object during search, run cleanups on the second pass, then execute the
// catch on the live throwing stack before restoring its parent context.
#pragma once
#include "cxxmeta.h"
#include <stdint.h>
#include <stddef.h>

#define CXX 0xe06d7363u
typedef U8 Byte;
typedef struct {
    Image image;
    U64 root;
    void (*destroy)(void *);
    const struct Catchable *catch_type;
    void *catch_dest, *catch_copy;
    int catch_reference;
} Binding;

static void *span(const Image *img, U64 rva, U64 bytes) {
    return rva < img->size && wxe_span(img, img->base + rva, bytes, 0)
        ? (void *)(img->base + rva) : NULL;
}
static int executable(const Image *img, U64 pc) { return wxe_span(img, pc, 4, 1); }
static U32 read32(const Byte *at) { U32 v; __builtin_memcpy(&v, at, 4); return v; }
static int in_stack(Bounds b, U64 p, U64 size) {
    return p >= b.low && p < b.high && size && size <= b.high - p;
}
static void duplicate(void *dst, const void *src, U64 bytes) {
    __builtin_memmove(dst, src, bytes);
}

// The PE32+ ThrowInfo, PMD adjustments, reference binding and copy
// constructor ABI are shared. Only frame layout and EH maps differ.
static int valid_binding(Record *, const struct Catchable *, int);
#define WXE_CXX_VALIDATE_BINDING valid_binding
#define WXE_CXX_OBJECTS_ONLY
#define Frame Binding
#define params info
#define image_at wxe_data_image
#define user_stack wxe_stack
#include "../cxxframe.h"
#undef user_stack
#undef image_at
#undef params
#undef Frame
#undef WXE_CXX_OBJECTS_ONLY
#undef WXE_CXX_VALIDATE_BINDING

// Validate the subobject and virtual-base metadata before the shared
// PE32+ copier dereferences them. A simple pointer catch adjusts its
// pointed-to object, whereas a reference binds to the original slot.
static int valid_binding(Record *r, const Catchable *t, int ref) {
    U64 object = r->info[1];
    if (!t->size || !wxe_readable(object, 1)) return 0;
    if (!ref && (t->flags & TYPE_SIMPLE)) {
        if (!wxe_readable(object, t->size)) return 0;
        if (t->size != 8 || (!t->offset && t->vbptr < 0)) return 1;
        __builtin_memcpy(&object, (void *)object, 8);
        if (!object) return 1;
    }
    U64 adjusted = object + (int64_t)t->offset;
    if (t->vbptr >= 0) {
        U64 at = object + t->vbptr, table;
        if ((at & 7) || !wxe_readable(at, 8)) return 0;
        __builtin_memcpy(&table, (void *)at, 8);
        U64 slot = table + (int64_t)t->vbtable;
        if (!wxe_readable(slot, 4)) return 0;
        adjusted += (U64)t->vbptr + (int32_t)read32((const Byte *)slot);
    }
    return wxe_readable(adjusted, ref || (t->flags & TYPE_SIMPLE) ? 1 : t->size);
}

struct CxxTarget {
    Binding binding;
    CxxCatch block;
    int stop, outer_state;
};
typedef struct CatchScope {
    struct CatchScope *parent;
    Context *resume;
    Record *record;
    U64 root, callback_sp;
    int outer_state;
    void (*destroy)(void *);
} CatchScope;
typedef struct {
    CatchScope *active;
    void (*terminate_fn)(void);
} CxxThread;
static CxxThread *cxx_thread(void) {
    // WXE reserves two pages per TEB, including a private CRT tail.
    U8 *teb;
    __asm__ volatile ("mov %0, x18" : "=r"(teb));
    return (CxxThread *)(teb + 0x1fd0);
}
#include "cxxrt_state.h"

// Each live dispatcher owns a level on its stack. An exception that
// escapes a catch removes the older level from underneath the new one.
// Its record may refer to the same object on a rethrow, so compare the
// records themselves, never the object address.
struct CxxLevel {
    CxxLevel *parent;
    Record *record;
    Context *context;
    int throwing;
};

static void cxx_push(CxxLevel *level, Record *r, Context *ctx) {
    CxxRuntime *state = cxx_runtime();
    *level = (CxxLevel){state->top, r, ctx, 1};
    state->top = level;
    state->record = r;
    state->context = ctx;
    ++state->processing;
}

static void cxx_caught(Record *r) {
    CxxRuntime *state = cxx_runtime();
    CxxLevel *level = state->top;
    if (level && level->record == r && level->throwing) {
        level->throwing = 0;
        --state->processing;
    }
}

static void cxx_remove(const Record *r) {
    CxxRuntime *state = cxx_runtime();
    CxxLevel **link = &state->top;
    while (*link && (*link)->record != r) link = &(*link)->parent;
    if (!*link) return;
    if ((*link)->throwing) --state->processing;
    *link = (*link)->parent;
    state->record = state->top ? state->top->record : NULL;
    state->context = state->top ? state->top->context : NULL;
}

static NORETURN void cxx_terminate(void) {
    void (*fn)(void) = cxx_thread()->terminate_fn;
    if (fn && wxe_executable((U64)fn)) fn();
    terminate(3);
}

extern void RtlRaiseException(Record *);
extern void wxe_funclet_return(void);
EXPORT NORETURN void WxeCxxThrowException(void *object, void *metadata, void (*fatal)(void)) {
    CxxThread *thread = cxx_thread();
    thread->terminate_fn = fatal;
    Record record = {.code = CXX, .flags = NONCONTINUABLE, .count = 4};
    if (!object && !metadata) {
        if (!thread->active || thread->active->record->code != CXX) cxx_terminate();
        record = *thread->active->record;
        record.flags = NONCONTINUABLE;
    } else {
        Image image;
        if (!object || !wxe_data_image((U64)metadata, &image)) cxx_terminate();
        record.info[0] = 0x19930520;
        record.info[1] = (U64)object;
        record.info[2] = (U64)metadata;
        record.info[3] = image.base;
    }
    RtlRaiseException(&record);
    cxx_terminate();
}

static void cxx_leave(CatchScope *scope, const Record *escaping) {
    cxx_thread()->active = scope->parent;
    if (scope->record->code == CXX) cxx_remove(scope->record);
    U64 object = scope->record->info[1];
    if (!scope->destroy || (escaping && escaping->code == CXX && escaping->info[1] == object)) return;
    for (CatchScope *outer = scope->parent; outer; outer = outer->parent)
        if (outer->record->code == CXX && outer->record->info[1] == object) return;
    scope->destroy((void *)object);
}

static NORETURN void cxx_enter(Record *record, Context *ctx, CxxTarget *choice) {
    Binding *b = &choice->binding;
    CxxCatch *block = &choice->block;
    CatchScope scope = {
        .parent = cxx_thread()->active, .resume = ctx, .record = record,
        .root = b->root, .outer_state = choice->outer_state, .destroy = b->destroy,
    };
    cxx_thread()->active = &scope;
    if (record->code == CXX) cxx_caught(record);
    U64 pc = wxe_funclet(NULL, (void *)b->root, (void *)(b->image.base + block->handler),
                         ctx, &scope.callback_sp);
    cxx_leave(&scope, NULL);
    if (block->count) {
        if (pc >= block->count) cxx_terminate();
        pc = b->image.base + block->continuation[pc];
    }
    if (!executable(&b->image, pc)) cxx_terminate();
    ctx->pc = pc;
    RtlRestoreContext(ctx, record);
}

static void cxx_cleanup(const CxxMeta *m, int state, int stop, U64 root, Context *ctx) {
    while (state > stop) {
        CxxStep step;
        if (!cxx_step(m, state, &step) || step.next >= state) cxx_terminate();
        state = step.next;
        if (!step.kind) continue;
        void *fn = (void *)(m->image.base + step.action);
        if (step.kind == 3) {
            wxe_funclet(NULL, (void *)root, fn, ctx, 0);
        } else {
            U64 at = root + (int64_t)step.object;
            if (!in_stack(wxe_stack(), at, step.kind == 2 ? 8 : 1)) cxx_terminate();
            void *object = step.kind == 2 ? *(void **)at : (void *)at;
            if (!wxe_readable((U64)object, 1)) cxx_terminate();
            ((void (*)(void *))fn)(object);
        }
    }
}

static int cxx_handle(Record *r, U64 frame, Context *origin, Dispatch *d, U32 version) {
    if (!r || !d || !origin || !d->context || !d->function || frame != d->establisher) return 1;
    U64 pc = d->pc - (d->unwound ? 4 : 0);
    Image img;
    CxxMeta m;
    if (!wxe_image(pc, &img) || img.base != d->base ||
        !cxx_open(&m, &img, version, d->data, d->function->begin, (U32)(pc - img.base))) return 1;
    if (r->code != CXX && (m.flags & 1)) return 1;
    int state = d->override ? d->state : m.state;
    U64 root = m.is_catch ? d->root : frame;
    if (!root || state < -1 || state >= (int)m.states) return 1;
    if (r->flags & UNWINDING) {
        cxx_cleanup(&m, state, d->selected ? d->selected->stop : m.floor, root, d->context);
        return 1;
    }

    for (U32 i = 0; state >= 0 && i < m.tries; ++i) {
        CxxTry t;
        if (!cxx_try(&m, i, &t)) return 1;
        if (state < t.low || state > t.high || t.low < m.floor) continue;
        CxxTarget chosen = {.binding = {.image = img, .root = root}, .stop = t.low};
        for (U32 j = 0; j < t.count; ++j) {
            CxxCatch *c = &chosen.block;
            if (!cxx_catch(&m, &t, j, c)) return 1;
            CatchBlock block = {c->flags, c->type, c->dest, c->handler, c->parent};
            int match = match_object(r, &chosen.binding, &block);
            if (match < 0) return 1;
            if (!match) continue;
            CxxStep outer;
            if (!cxx_step(&m, t.low, &outer)) return 1;
            chosen.outer_state = outer.next;
            build_catch_object(&chosen.binding, r);
            transfer(r, origin, (Destination){frame, img.base + c->handler, 0, d->history, &chosen});
        }
    }
    if ((m.flags & 4) && !m.is_catch) cxx_terminate();
    return 1;
}
EXPORT int WxeCxxFrameHandler3(Record *r, U64 f, Context *c, Dispatch *d) {
    return cxx_handle(r, f, c, d, 3);
}
EXPORT int WxeCxxFrameHandler4(Record *r, U64 f, Context *c, Dispatch *d) {
    return cxx_handle(r, f, c, d, 4);
}
