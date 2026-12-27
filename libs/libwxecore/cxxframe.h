// SPDX-License-Identifier: MIT
// C++ frames of Microsoft's compiler for x64 (FH3), with image-relative
// references. A damaged or unknown frame must never look like an accepted
// catch.
#pragma once

typedef struct {
    U32 magic, states, cleanup, tries, try_map, entries, ip_map, helper, types, flags;
} FuncInfo;
typedef struct { U32 ip; int state; } StateEntry;
typedef struct { int next; U32 action; } UnwindStep;
typedef struct TryBlock { int low, high, last; U32 count, handlers; } TryBlock;
typedef struct { U32 flags, type; int dest; U32 handler; int parent; } CatchBlock;
typedef struct { U32 flags, destroy, forward, types; } ThrowInfo;
typedef struct Catchable { U32 flags, type; int offset, vbptr, vbtable; U32 size, copy; } Catchable;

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

#ifndef WXE_CXX_OBJECTS_ONLY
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

#endif

// Where the part of an object lies that a catch block names. A virtual base
// is found through the table that the object points to.
static Byte *adjust(void *object, const Catchable *type) {
    Byte *at = (Byte *)object + type->offset;
    if (type->vbptr >= 0) {
        const Byte *table = *(const Byte **)((Byte *)object + type->vbptr);
        at += type->vbptr + (int32_t)read32(table + type->vbtable);
    }
    return at;
}

enum { CATCH_REFERENCE = 8, CATCH_ONLY_CXX = 0x40, CATCH_FLAGS = 0x5f };
enum { TYPE_SIMPLE = 1, TYPE_BY_REFERENCE = 2, TYPE_VIRTUAL_BASE = 4 };

// Does this block catch the exception? Then the frame learns how its variable
// gets its value. -1: the records make no sense.
static int match_object(Record *record, Frame *f, const CatchBlock *block) {
    f->destroy = NULL;
    f->catch_type = NULL;
    f->catch_dest = NULL;
    if (block->flags & ~(U32)CATCH_FLAGS)
        return -1;
    if (record->code != CXX) // only a catch (...) of a program built that way
        return !block->type && !(block->flags & CATCH_ONLY_CXX);
    Image thrown;
    const ThrowInfo *info;
    const U32 *types = throw_types(record, &thrown, &info);
    if (!types)
        return -1;
    void *destroy = info->destroy ? span(&thrown, info->destroy, 1) : NULL;
    if (info->destroy && (!destroy || !executable(&thrown, (U64)destroy)))
        return -1;
    if (!block->type) {
        f->destroy = destroy;
        return block->dest ? -1 : 1;
    }
    const int reference = (block->flags & CATCH_REFERENCE) != 0;
    if (info->flags & 7u & ~block->flags) // const, volatile, unaligned
        return 0;
    for (U32 i = 1; i <= types[0]; ++i) {
        const Catchable *type = span(&thrown, types[i], sizeof(*type));
        if (!type || !type->type)
            return -1;
        if (!same_type(&f->image, block->type, &thrown, type->type) ||
            ((type->flags & TYPE_BY_REFERENCE) && !reference))
            continue;
        if (block->dest) {
            U64 dest = f->root + (int64_t)block->dest;
            if (!in_stack(user_stack(), dest, reference ? sizeof(void *) : type->size))
                return -1;
            f->catch_copy = type->copy && !reference ? span(&thrown, type->copy, 1) : NULL;
            if (type->copy && !reference && (!f->catch_copy || !executable(&thrown, (U64)f->catch_copy)))
                return -1;
#ifdef WXE_CXX_VALIDATE_BINDING
            if (!WXE_CXX_VALIDATE_BINDING(record, type, reference))
                return -1;
#endif
            f->catch_dest = (void *)dest;
            f->catch_type = type;
            f->catch_reference = reference;
        }
        f->destroy = destroy;
        return 1;
    }
    return 0;
}

// Give the variable of the catch block its value. This happens before the
// objects between the throw and the catch end.
static void build_catch_object(Frame *f, Record *record) {
    const Catchable *type = f->catch_type;
    void *object = (void *)record->params[1], *dest = f->catch_dest;
    if (!type) return;
    if (f->catch_reference) {
        *(void **)dest = adjust(object, type);
    } else if (type->flags & TYPE_SIMPLE) {
        duplicate(dest, object, type->size);
        // A pointer to a class becomes a pointer to its base.
        if (type->size == sizeof(void *) && *(void **)dest && (type->offset || type->vbptr >= 0))
            *(void **)dest = adjust(*(void **)dest, type);
    } else if (!f->catch_copy) {
        duplicate(dest, adjust(object, type), type->size);
    } else if (type->flags & TYPE_VIRTUAL_BASE) {
        ((void (*)(void *, void *, int))f->catch_copy)(dest, adjust(object, type), 1);
    } else {
        ((void (*)(void *, void *))f->catch_copy)(dest, adjust(object, type));
    }
}

#ifndef WXE_CXX_OBJECTS_ONLY
// Older compilers end the record earlier: version 0 has no list of allowed
// types, and only version 2 has flags.
static U32 function_version(const FuncInfo *fi) { return (fi->magic & 0x1fffffffu) - 0x19930520u; }
static U32 function_flags(const FuncInfo *fi) { return function_version(fi) == 2 ? fi->flags : 0; }

// A catch block is a function of its own. Which one is this, if any?
static const TryBlock *catch_of(const Image *img, const FuncInfo *fi, const TryBlock *tries,
                                U32 start, const CatchBlock **found) {
    for (U32 i = 0; i < fi->tries; ++i) {
        const CatchBlock *blocks = span(img, tries[i].handlers, (U64)tries[i].count * sizeof(*blocks));
        for (U32 j = 0; blocks && tries[i].count <= 4096 && j < tries[i].count; ++j)
            if (blocks[j].handler == start) {
                *found = &blocks[j];
                return &tries[i];
            }
    }
    return NULL;
}

// Large functions have several entries. Chained ones lead to the first.
static U32 function_start(const Image *img, const Function *entry) {
    for (int i = 0; entry && i < 32; ++i) {
        const Byte *info = span(img, entry->unwind, 4);
        if (!info || !(info[0] >> 3 & 4))
            return entry->begin;
        entry = span(img, entry->unwind + 4 + ((info[2] + 1u) & ~1u) * 2, sizeof(*entry));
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
    const U32 version = fi ? function_version(fi) : 3, flags = fi ? function_flags(fi) : 0;
    if (version > 2 || (version && fi->types) || (flags & ~5u) || fi->states > 65536 || fi->entries > 65536 || fi->tries > 4096)
        return 0;
    // Programs choose with a compiler option whether other exceptions count.
    if (record->code != CXX && (flags & 1))
        return 1;
    const StateEntry *ips = span(img, fi->ip_map, fi->entries * sizeof(*ips));
    const UnwindStep *steps = fi->states ? span(img, fi->cleanup, fi->states * sizeof(*steps)) : NULL;
    const TryBlock *tries = fi->tries ? span(img, fi->try_map, fi->tries * sizeof(*tries)) : NULL;
    if (!ips || (fi->states && (!steps || !fi->cleanup)) || (fi->tries && !tries))
        return 0;

    // Variables always lie in the frame of the function itself. Its catch
    // blocks keep the address.
    const U32 start = function_start(img, d->entry);
    const CatchBlock *block = NULL;
    const TryBlock *inside = catch_of(img, fi, tries, start, &block);
    f->root = f->land.frame;
    if (inside) {
        U64 at = f->land.frame + (int64_t)block->parent;
        if (!in_stack(user_stack(), at, 8))
            return 0;
        f->root = *(const U64 *)at;
        if (f->root <= f->land.frame || !in_stack(user_stack(), f->root, 8))
            return 0;
    }

    int state = inside ? inside->high + 1 : -1;
    if (f->left && f->left->catch_block) {
        // One of its catch blocks was running: the try block is over.
        int low = f->left->catch_block->low;
        if (low < 0 || (U32)low >= fi->states)
            return 0;
        state = steps[low].next;
    } else {
        U64 pc = d->control_pc - d->image_base;
        for (U32 i = 0; i < fi->entries && ips[i].ip <= pc; ++i)
            if (!inside || ips[i].ip >= start)
                state = ips[i].state;
    }
    const int floor = inside ? inside->high : -1;
    if (state >= 0 && (U32)state >= fi->states)
        return 0;
    if (record->flags & 2) {
        int stop = f->catching ? f->stop_state : floor;
        while (state > stop) {
            UnwindStep step = steps[state];
            if (step.next >= state || step.next < -1)
                return 0;
            if (step.action) {
                void *fn = span(img, step.action, 1);
                if (!fn)
                    return 0;
                ((void (*)(void *, U64))fn)(NULL, f->root);
            }
            state = step.next;
        }
        return 1;
    }
    for (U32 i = 0; state >= 0 && i < fi->tries; ++i) {
        const TryBlock *t = &tries[i];
        // Blocks around a catch block belong to the frame of the function.
        if (state < t->low || state > t->high || t->low <= floor)
            continue;
        const CatchBlock *catches = span(img, t->handlers, (U64)t->count * sizeof(*catches));
        if (!catches || t->count > 4096 || t->low < 0)
            return 0;
        for (U32 j = 0; j < t->count; ++j) {
            int match = match_object(record, f, &catches[j]);
            if (match < 0)
                return 0;
            if (!match)
                continue;
            d->accepted = (U64)span(img, catches[j].handler, 1);
            if (!catches[j].handler || !d->accepted)
                return 0;
            f->catching = 1;
            f->stop_state = t->low;
            f->catch_block = t;
            return 1;
        }
    }
    // A noexcept function may handle exceptions itself. Only one that escapes
    // ends the program (FH3 EHFlags bit 2).
    if ((flags & 4) && !inside)
        terminate();
    return 1;
}

EXPORT int __CxxFrameHandler3(Record *record, U64 frame, Context *ctx, Dispatch *d) {
    (void)ctx;
    if (d && d == thread_state()->active)
        d->invalid = frame != d->establisher || !handle_cpp(record, d);
    return 1;
}

void RtlCaptureContext(Context *) __attribute__((returns_twice));
U64 wxe_consolidate(U64 (*callback)(Record *), Record *, U64 *rsp);

// End the exception object unless a catch block further out still uses it.
static void destroy_object(Dispatch *outer, void *object, void (*destroy)(void *)) {
    for (; outer; outer = outer->parent)
        if (outer->object == object)
            return;
    if (destroy)
        destroy(object);
}

// An exception leaves a running catch block for good. If it is the same one,
// thrown again, the next catch block takes over the object.
static void leave_catch(Frame *f, const Record *record) {
    Dispatch *c = f->left;
    void *object = c ? c->object : NULL;
    if (!object)
        return;
    c->object = NULL;
    if (record->code != CXX || record->params[1] != (U64)object)
        destroy_object(c->parent, object, c->destroy);
}

static U64 enter_catch(Record *argument) {
    Dispatch *c = (Dispatch *)argument;
    return ((U64 (*)(void *, U64))c->accepted)(NULL, c->frame->root);
}

// Run a catch block on top of the stack that threw, so the object stays
// alive. For exceptions out of the block its caller is the function it belongs
// to. Returns the address to continue at, or 0 if such an exception has
// already found its own way out.
static __declspec(noinline) U64 run_catch(ThreadState *thread, Frame *f, Pointers *info, U64 target,
                                          Dispatch **crossed) {
    Context resume;
    Dispatch c;
    clear(&c, sizeof c);
    c.frame = f;
    c.accepted = target;
    c.catch_block = f->catch_block;
    c.object = info->record->code == CXX ? (void *)info->record->params[1] : NULL;
    c.destroy = f->destroy;
    c.original = info;
    c.resume = &resume;
    c.live = (U64)&c ^ LIVE;
    c.parent = thread->active;
    // From here on the exception counts as caught.
    Level *level = &thread->levels[thread->depth - 1];
    if (level->throwing) {
        level->throwing = 0;
        --thread->processing;
    }
    thread->active = &c;
    U64 next = 0;
    RtlCaptureContext(&resume);
    if (!c.transferred)
        next = wxe_consolidate(enter_catch, (Record *)&c, &c.callback_sp);
    c.live = 0;
    thread->active = c.parent;
    if (c.transferred) {
        if (c.propagate)
            *crossed = c.propagate;
        return 0;
    }
    if (c.object)
        destroy_object(c.parent, c.object, c.destroy);
    if (!span(&f->image, next - (U64)f->image.base, 1))
        fatal(info->record->code);
    return next;
}
#endif
