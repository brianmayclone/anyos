// SPDX-License-Identifier: MIT
// MSVC x64 FH3 uses image-relative references. Catch trivial values by
// copy and stack-resident objects by reference at a fixed displacement.
// An unsupported language frame must never look like an accepted catch.
#pragma once

typedef struct {
    U32 magic, states, cleanup, tries, try_map, entries, ip_map, helper, types, flags;
} FuncInfo;
typedef struct { U32 ip; int state; } StateEntry;
typedef struct { int next; U32 action; } UnwindStep;
typedef struct { int low, high, last; U32 count, handlers; } TryBlock;
typedef struct { U32 flags, type; int dest; U32 handler; int parent; } CatchBlock;
typedef struct { U32 flags, destroy, forward, types; } ThrowInfo;
typedef struct { U32 flags, type; int offset, vbptr, vbtable; U32 size, copy; } Catchable;

static int same_type(const Image *lhs, U32 left, const Image *rhs, U32 right) {
    // TypeDescriptor contains a vtable and a cached name before the
    // null-terminated decorated name. Identical types can live in two DLLs.
    for (U64 i = 16; i < 1040; ++i) {
        const Byte *a = span(lhs, left + i, 1);
        const Byte *b = span(rhs, right + i, 1);
        if (!a || !b || *a != *b)
            return 0;
        if (!*a)
            return i > 16;
    }
    return 0;
}

static const U32 *throw_types(const Record *record, Image *img, const ThrowInfo **metadata) {
    Image thrown;
    if (record->count != 4 || record->params[0] != 0x19930520 || !record->params[1] ||
        !image_at(record->params[2], &thrown) || record->params[3] != (U64)thrown.base)
        return NULL;
    const ThrowInfo *info = span(&thrown, record->params[2] - record->params[3], sizeof(*info));
    if (!info || info->forward || !info->types)
        return NULL;
    const U32 *types = span(&thrown, info->types, 8);
    if (!types || !types[0] || types[0] > 4096 ||
        !span(&thrown, info->types, (types[0] + 1) * sizeof(*types)))
        return NULL;
    *img = thrown;
    *metadata = info;
    return types;
}

// Restrict diagnostics to the first TypeDescriptor's decorated name. No
// access to the thrown object, exception text or arbitrary pointer strings.
static U32 thrown_name(const Record *record, char *out) {
    Image img;
    const ThrowInfo *metadata;
    const U32 *types = throw_types(record, &img, &metadata);
    if (!types || !types[1])
        return 0;
    const Catchable *root = span(&img, types[1], sizeof(*root));
    if (!root || !root->type || !span(&img, root->type, 17))
        return 0;
    U32 n = import_name(&img, (U64)img.base + root->type + 16, out);
    return n > 1 && out[0] == '.' ? n : 0;
}

static int match_object(Record *record, Frame *f, const CatchBlock *block) {
    Image thrown;
    const ThrowInfo *info;
    const U32 *types = throw_types(record, &thrown, &info);
    if (!types)
        return -1;
    const Catchable *root = span(&thrown, types[1], sizeof(*root));
    if (!root || !root->size || root->offset || root->vbptr != -1 ||
        !in_stack(user_stack(), record->params[1], root->size))
        return -1;
    void *destroy = info->destroy ? span(&thrown, info->destroy, 1) : NULL;
    if (info->destroy && (!destroy || !executable(&thrown, (U64)destroy)))
        return -1;
    if (!block->type) {
        f->destroy = destroy;
        return block->dest ? -1 : 1;
    }
    for (U32 i = 1; i <= types[0]; ++i) {
        const Catchable *object = span(&thrown, types[i], sizeof(*object));
        if (!object || !object->type)
            return -1;
        if (!same_type(&f->image, block->type, &thrown, object->type))
            continue;
        int reference = block->flags & 8;
        if ((block->flags & ~11u) || object->offset < 0 || object->vbptr != -1 ||
            !object->size || object->size > root->size ||
            (U32)object->offset > root->size - object->size)
            return -1;
        if (!reference && (object->flags != 1 || object->copy || object->offset ||
                           object->size > 16 || destroy))
            return -1;
        if (reference) {
            if (object->flags & ~3u)
                return -1;
            if ((info->flags & 3u) & ~block->flags)
                return 0;
            f->catch_ref = (void *)(record->params[1] + (U32)object->offset);
        }
        if (block->dest) {
            U64 dest = f->land.frame + (int64_t)block->dest;
            U32 bytes = reference ? sizeof(void *) : object->size;
            if (block->dest < 0 || !in_stack(user_stack(), dest, bytes))
                return -1;
            f->catch_dest = (void *)dest;
            f->catch_size = bytes;
        }
        f->destroy = destroy;
        return 1;
    }
    return 0;
}

static int handle_cpp(Record *record, Dispatch *d) {
    Frame *f = d->frame;
    const Image *img = &f->image;
    const Byte *where = span(img, (U64)d->data - d->image_base, 4);
    if (!where)
        return 0;
    const FuncInfo *fi = span(img, read32(where), sizeof(*fi));
    if (!fi || (fi->magic & 0x1fffffffu) != 0x19930522 || fi->types || (fi->flags & ~5u) ||
        fi->states > 65536 || fi->entries > 65536 || fi->tries > 4096)
        return 0;
    if (record->code != CXX)
        return (fi->flags & 1) != 0;
    const StateEntry *ips = span(img, fi->ip_map, fi->entries * sizeof(*ips));
    if (!ips)
        return 0;
    U64 pc = d->control_pc - d->image_base;
    int state = -1;
    for (unsigned i = 0; i < fi->entries && ips[i].ip <= pc; ++i)
        state = ips[i].state;
    // A noexcept frame may handle exceptions locally. Only an exception
    // escaping the frame invokes termination (FH3 EHFlags bit 2).
    if (state < 0) {
        if ((fi->flags & 4) && !(record->flags & 2))
            terminate();
        return 1;
    }
    if ((U32)state >= fi->states)
        return 0;
    if (record->flags & 2) {
        const UnwindStep *steps = span(img, fi->cleanup, fi->states * sizeof(*steps));
        if (!steps || !fi->cleanup)
            return 0;
        int stop = f->catching ? f->stop_state : -1;
        while (state > stop) {
            UnwindStep step = steps[state];
            if (step.next >= state || step.next < -1)
                return 0;
            if (step.action) {
                void *fn = span(img, step.action, 1);
                if (!fn)
                    return 0;
                ((void (*)(void *, U64))fn)(NULL, f->land.frame);
            }
            state = step.next;
        }
        return 1;
    }
    const TryBlock *tries = span(img, fi->try_map, fi->tries * sizeof(*tries));
    if (!tries && fi->tries)
        return 0;
    for (unsigned i = 0; i < fi->tries; ++i) {
        const TryBlock *t = &tries[i];
        if (state < t->low || state > t->high)
            continue;
        const CatchBlock *catches = span(img, t->handlers, (U64)t->count * sizeof(*catches));
        if (!catches || t->count > 4096 || t->low < 0)
            return 0;
        for (unsigned j = 0; j < t->count; ++j) {
            const CatchBlock *block = &catches[j];
            int match = match_object(record, f, block);
            if (match < 0)
                return 0;
            if (!match)
                continue;
            d->accepted = (U64)span(img, block->handler, 1);
            if (!block->handler || !d->accepted)
                return 0;
            f->catching = 1;
            f->stop_state = t->low - 1;
            f->catch_info = fi;
            f->catch_block = t;
            return 1;
        }
    }
    if (fi->flags & 4)
        terminate();
    return 1;
}

EXPORT int __CxxFrameHandler3(Record *record, U64 frame, Context *ctx, Dispatch *d) {
    (void)ctx;
    if (d && d == thread_state()->active)
        d->invalid = frame != d->establisher || !handle_cpp(record, d);
    return 1;
}

// A helper called by a catch can itself catch and rethrow the current
// object. Stop the nested search at the active funclet. The suspended
// dispatcher owns its frame array and exception object.
typedef struct CatchTransfer {
    Context resume;
    Frame *frame;
    U64 handler;
    volatile int requested;
} CatchTransfer;

void RtlCaptureContext(Context *) __attribute__((returns_twice));

static int rethrow_boundary(CatchTransfer *pending, U64 pc) {
    Frame *f = pending->frame;
    const Image *img = &f->image;
    Function *funclet = lookup(img, pending->handler);
    if (!funclet || pc < (U64)img->base || pc - (U64)img->base >= img->size ||
        lookup(img, pc) != funclet)
        return 0;
    const FuncInfo *fi = f->catch_info;
    const TryBlock *t = f->catch_block;
    // Do not skip enclosing try regions, live destructors or a nested
    // catch inside the same function.
    if (fi->tries != 1 || t->low != 0 || !fi->cleanup)
        return -1;
    const UnwindStep *steps = span(img, fi->cleanup, fi->states * sizeof(*steps));
    const StateEntry *ips = span(img, fi->ip_map, fi->entries * sizeof(*ips));
    if (!steps || !ips)
        return -1;
    int state = -1;
    for (U32 i = 0; i < fi->entries && ips[i].ip <= pc - (U64)img->base; ++i)
        if (ips[i].ip >= pending->handler - (U64)img->base)
            state = ips[i].state;
    if (state < 0 && fi->states == 2 && t->last == 1 && t->high == 0)
        state = 1;
    if (state <= t->high || state > t->last || (U32)state >= fi->states)
        return -1;
    while (state >= 0) {
        UnwindStep step = steps[state];
        if (step.action || step.next >= state || step.next < -1)
            return -1;
        state = step.next;
    }
    return 1;
}

static __declspec(noinline) U64 run_catch(ThreadState *thread, Frame *f, Record *record, U64 target) {
    if (f->catch_dest) {
        const void *value = f->catch_ref ? (const void *)&f->catch_ref : (const void *)record->params[1];
        duplicate(f->catch_dest, value, f->catch_size);
    }
    CatchTransfer transfer;
    CatchTransfer *previous = thread->rethrow;
    transfer.frame = f;
    transfer.handler = target;
    transfer.requested = 0;
    thread->rethrow = &transfer;
    --thread->processing;
    RtlCaptureContext(&transfer.resume);
    U64 resume = transfer.requested ? 0 : ((U64 (*)(void *, U64))target)(NULL, f->land.frame);
    thread->rethrow = previous;
    if (!transfer.requested && f->destroy && !f->borrowed)
        f->destroy((void *)record->params[1]);
    ++thread->processing;
    if (transfer.requested)
        return 0;
    if (!span(&f->image, resume - (U64)f->image.base, 1))
        fatal(record->code);
    return resume;
}
