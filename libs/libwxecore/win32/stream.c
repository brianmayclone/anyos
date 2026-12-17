// SPDX-License-Identifier: MIT
// Process-local HGLOBAL storage and OLE streams for both Windows ABIs.
#include "dispatcher.h"

typedef uintptr_t Handle;
typedef uint64_t U64;
typedef unsigned char Byte;
DISPATCH_IMPORT Handle __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(Handle, u32, size_t);
DISPATCH_IMPORT void *__stdcall HeapReAlloc(Handle, u32, void *, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(Handle, u32, void *);

static void *allocate(size_t n) { return HeapAlloc(GetProcessHeap(), 8, n); }
static void drop(void *p) {
    if (p)
        HeapFree(GetProcessHeap(), 0, p);
}

enum { MOVEABLE = 2, ZEROINIT = 0x40, BLOCKS = 512 };
typedef struct {
    Handle handle;
    Byte busy;
    Byte *bytes;
    size_t size;
    u32 pins, streams;
    int owned;
} Block;
static Block blocks[BLOCKS];
static Handle generation;

// The low bits distinguish handles from aligned fixed memory. A stream
// keeps its slot alive, even if a fixed allocation moves during a resize.
static void lock(Block *b) {
    while (__atomic_test_and_set(&b->busy, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void unlock(Block *b) { __atomic_clear(&b->busy, __ATOMIC_RELEASE); }
static Handle key(Block *b) { return __atomic_load_n(&b->handle, __ATOMIC_ACQUIRE); }
static void publish(Block *b, Handle value) { __atomic_store_n(&b->handle, value, __ATOMIC_RELEASE); }

static Block *lookup(Handle h) {
    if (h) {
        size_t first = (h & MOVEABLE) ? ((h >> 2) & (BLOCKS - 1)) : 0;
        size_t end = (h & MOVEABLE) ? first + 1 : BLOCKS;
        for (size_t i = first; i < end; i++) {
            Block *b = blocks + i;
            if (key(b) != h)
                continue;
            lock(b);
            if (key(b) == h)
                return b;
            unlock(b);
        }
    }
    SetLastError(6);
    return NULL;
}
static void destroy(Block *b) {
    Byte *bytes = b->bytes;
    b->bytes = NULL;
    b->size = b->pins = b->streams = b->owned = 0;
    publish(b, 0);
    unlock(b);
    drop(bytes);
}

WIN(GlobalAlloc, 8) void *GlobalAlloc(u32 flags, size_t n) {
    if (flags & ~(MOVEABLE | ZEROINIT)) {
        SetLastError(50);
        return NULL;
    }
    int movable = flags & MOVEABLE;
    Byte *data = NULL;
    if (n || !movable) {
        data = allocate(n ? n : 1);
        if (!data) {
            SetLastError(8);
            return NULL;
        }
    }
    for (size_t i = 0; i < BLOCKS; i++) {
        Block *b = blocks + i;
        if (key(b))
            continue;
        lock(b);
        if (key(b)) {
            unlock(b);
            continue;
        }
        Handle h = (Handle)data;
        if (movable) {
            Handle tag = __atomic_add_fetch(&generation, 1, __ATOMIC_RELAXED);
            h = ((tag * BLOCKS + i) << 2) | MOVEABLE;
        }
        b->size = n;
        b->bytes = data;
        publish(b, h);
        unlock(b);
        return (void *)h;
    }
    drop(data);
    SetLastError(8);
    return NULL;
}
WIN(GlobalFree, 4) void *GlobalFree(void *h) {
    if (!h)
        return NULL;
    Block *b = lookup((Handle)h);
    if (!b)
        return h;
    if (b->streams) {
        unlock(b);
        SetLastError(212); // ERROR_LOCKED
        return h;
    }
    destroy(b);
    return NULL;
}
WIN(GlobalLock, 4) void *GlobalLock(void *h) {
    Block *b = lookup((Handle)h);
    if (!b)
        return NULL;
    void *p = b->bytes;
    if (!p)
        SetLastError(157); // ERROR_DISCARDED
    else if ((Handle)h & MOVEABLE) {
        if (b->pins == 255) {
            SetLastError(212);
            p = NULL;
        } else
            ++b->pins;
    }
    unlock(b);
    return p;
}
int WIN(GlobalUnlock, 4) GlobalUnlock(void *h) {
    Block *b = lookup((Handle)h);
    if (!b)
        return 0;
    int result = 1;
    if ((Handle)h & MOVEABLE) {
        if (!b->pins) {
            SetLastError(158); // ERROR_NOT_LOCKED
            result = 0;
        } else if (!--b->pins) {
            SetLastError(0);
            result = 0;
        }
    }
    unlock(b);
    return result;
}
size_t WIN(GlobalSize, 4) GlobalSize(void *h) {
    Block *b = lookup((Handle)h);
    if (!b)
        return 0;
    size_t size = b->size;
    unlock(b);
    return size;
}
u32 WIN(GlobalFlags, 4) GlobalFlags(void *h) {
    Block *b = lookup((Handle)h);
    if (!b)
        return 0x8000;
    u32 flags = b->pins | (b->bytes ? 0 : 0x4000);
    unlock(b);
    return flags;
}
WIN(GlobalHandle, 4) void *GlobalHandle(void *p) {
    for (unsigned i = 0; p && i < BLOCKS; ++i) {
        Block *b = blocks + i;
        if (!key(b))
            continue;
        lock(b);
        Handle h = b->bytes == p ? key(b) : 0;
        unlock(b);
        if (h)
            return (void *)h;
    }
    SetLastError(6);
    return NULL;
}

// WXE heap growth zeroes the new tail and leaves the old block intact on
// failure. Never move a block while an application holds a GlobalLock.
static int resize(Block *b, size_t n, int allow_move) {
    if (n == b->size)
        return 1;
    int movable = key(b) & MOVEABLE;
    if (b->pins || (!movable && !allow_move))
        return 0;
    Byte *next = NULL;
    if (n || !movable) {
        size_t amount = n ? n : 1;
        next = b->bytes ? HeapReAlloc(GetProcessHeap(), 8, b->bytes, amount) : allocate(amount);
        if (!next)
            return 0;
    } else
        drop(b->bytes);
    b->bytes = next;
    b->size = n;
    if (!movable)
        publish(b, (Handle)next);
    return 1;
}
WIN(GlobalReAlloc, 12) void *GlobalReAlloc(void *h, size_t n, u32 flags) {
    if (flags & ~(MOVEABLE | ZEROINIT)) {
        SetLastError(50);
        return NULL;
    }
    Block *b = lookup((Handle)h);
    if (!b)
        return NULL;
    int ok = !b->streams && resize(b, n, flags & MOVEABLE);
    if (!ok)
        SetLastError(b->pins || b->streams ? 212 : 8);
    Handle result = ok ? key(b) : 0;
    unlock(b);
    return (void *)result;
}

typedef struct {
    void *name;
    u32 type;
    U64 size;
    u32 times[6], mode, locks, clsid[4], state, reserved;
} Stat;
_Static_assert(sizeof(Stat) == (sizeof(void *) == 8 ? 80 : 72), "STATSTG layout");

typedef struct Stream Stream;
typedef struct {
    u32(__stdcall *query)(Stream *, const void *, void **);
    u32(__stdcall *add)(Stream *);
    u32(__stdcall *release)(Stream *);
    u32(__stdcall *read)(Stream *, void *, u32, u32 *);
    u32(__stdcall *write)(Stream *, const void *, u32, u32 *);
    u32(__stdcall *seek)(Stream *, int64_t, u32, U64 *);
    u32(__stdcall *set_size)(Stream *, U64);
    u32(__stdcall *copy)(Stream *, Stream *, U64, U64 *, U64 *);
    u32(__stdcall *commit)(Stream *, u32);
    u32(__stdcall *revert)(Stream *);
    u32(__stdcall *lock)(Stream *, U64, U64, u32);
    u32(__stdcall *unlock)(Stream *, U64, U64, u32);
    u32(__stdcall *stat)(Stream *, Stat *, u32);
    u32(__stdcall *clone)(Stream *, Stream **);
} Methods;
struct Stream {
    const Methods *methods;
    Block *block;
    U64 cursor;
    u32 refs;
};
static const Methods methods;
#ifdef _M_IX86
// GDI+ accepts arbitrary seekable IStream implementations. Read through
// the COM interface and restore the caller's position on all paths.
int wxe_read_image(void *stream, u8 **bytes, u32 *size) {
    Stream *s = stream;
    U64 saved, length;
    if (!s || !s->methods || !s->methods->read || !s->methods->seek)
        return 2;
    if (s->methods->seek(s, 0, 1, &saved) || saved > INT64_MAX)
        return 1;
    u8 *data = NULL;
    int status = 1;
    if (!s->methods->seek(s, 0, 2, &length) && length && length <= 32 * 1024 * 1024 &&
        !s->methods->seek(s, 0, 0, NULL)) {
        data = allocate((size_t)length);
        status = data ? 0 : 3;
        for (u32 at = 0; !status && at < length;) {
            u32 n = 0, remaining = (u32)length - at;
            u32 rc = s->methods->read(s, data + at, remaining, &n);
            if (rc > 1 || !n || n > remaining)
                status = 1;
            else
                at += n;
        }
    }
    if (s->methods->seek(s, (int64_t)saved, 0, NULL))
        status = 1;
    if (status)
        drop(data);
    else {
        *bytes = data;
        *size = (u32)length;
    }
    return status;
}
#endif
enum {
    POINTER = 0x80004003u,
    NO_INTERFACE = 0x80004002u,
    INVALID_ARG = 0x80070057u,
    NO_MEMORY = 0x8007000eu,
    BAD_FUNCTION = 0x80030001u,
    BAD_POINTER = 0x80030009u,
    MEDIUM_FULL = 0x80030070u,
    WRITE_FAULT = 0x8003001du
};
static u32 __stdcall add(Stream *s) { return __atomic_add_fetch(&s->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall release(Stream *s) {
    u32 count = __atomic_sub_fetch(&s->refs, 1, __ATOMIC_ACQ_REL);
    if (!count) {
        Block *b = s->block;
        lock(b);
        if (!--b->streams && b->owned)
            destroy(b);
        else
            unlock(b);
        drop(s);
    }
    return count;
}
static u32 __stdcall query(Stream *s, const void *iid, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    if (!iid)
        return POINTER;
    u32 id[4];
    __builtin_memcpy(id, iid, sizeof id);
    // IUnknown, IStream and ISequentialStream have the same vtable prefix.
    if (!(((id[0] == 0 || id[0] == 12) && !id[1] && id[2] == 0xc0 && id[3] == 0x46000000) ||
          (id[0] == 0x0c733a30 && id[1] == 0x11ce2a1c && id[2] == 0xaa00e5ad && id[3] == 0x3d774400)))
        return NO_INTERFACE;
    add(s);
    *out = s;
    return 0;
}
static u32 __stdcall read_stream(Stream *s, void *p, u32 n, u32 *done) {
    if (done)
        *done = 0;
    if (!p && n)
        return BAD_POINTER;
    Block *b = s->block;
    lock(b);
    size_t available = s->cursor < b->size ? b->size - (size_t)s->cursor : 0;
    u32 take = n > available ? (u32)available : n;
    if (take) {
        __builtin_memcpy(p, b->bytes + (size_t)s->cursor, take);
        s->cursor += take;
    }
    unlock(b);
    if (done)
        *done = take;
    return take == n ? 0 : 1;
}
static u32 __stdcall write_stream(Stream *s, const void *p, u32 n, u32 *done) {
    if (done)
        *done = 0;
    if (!n)
        return 0;
    if (!p)
        return BAD_POINTER;
    Block *b = s->block;
    lock(b);
    if (s->cursor > SIZE_MAX - n || (s->cursor + n > b->size && !resize(b, (size_t)s->cursor + n, 1))) {
        unlock(b);
        return MEDIUM_FULL;
    }
    __builtin_memcpy(b->bytes + (size_t)s->cursor, p, n);
    s->cursor += n;
    unlock(b);
    if (done)
        *done = n;
    return 0;
}
static u32 __stdcall seek(Stream *s, int64_t delta, u32 origin, U64 *out) {
    if (origin > 2)
        return BAD_FUNCTION;
    Block *b = s->block;
    lock(b);
    U64 base = origin == 0 ? 0 : origin == 1 ? s->cursor : b->size;
    U64 pos = base + (U64)delta;
    if (delta < 0 ? pos > base : pos < base) {
        unlock(b);
        return BAD_FUNCTION;
    }
    s->cursor = pos;
    unlock(b);
    if (out)
        *out = pos;
    return 0;
}
static u32 __stdcall set_size(Stream *s, U64 n) {
    if (n > SIZE_MAX)
        return MEDIUM_FULL;
    Block *b = s->block;
    lock(b);
    int ok = resize(b, (size_t)n, 1);
    unlock(b);
    return ok ? 0 : MEDIUM_FULL;
}
static u32 __stdcall copy_to(Stream *s, Stream *dst, U64 n, U64 *read_count, U64 *written_count) {
    if (read_count)
        *read_count = 0;
    if (written_count)
        *written_count = 0;
    if (!dst)
        return BAD_POINTER;
    // Bound a copy to the original EOF. An append through a clone can
    // otherwise extend the input while it is being read.
    Block *b = s->block;
    lock(b);
    size_t available = s->cursor < b->size ? b->size - (size_t)s->cursor : 0;
    if (n > available)
        n = available;
    if (n && dst->methods == &methods && dst->block == b) {
        if (dst->cursor > SIZE_MAX - n ||
            (dst->cursor + n > b->size && !resize(b, (size_t)(dst->cursor + n), 1))) {
            unlock(b);
            return MEDIUM_FULL;
        }
        // Offsets remain valid across resize. Copy overlapping ranges
        // in the direction that preserves unread bytes.
        Byte *from = b->bytes + (size_t)s->cursor;
        Byte *to = b->bytes + (size_t)dst->cursor;
        if (to > from) {
            for (size_t i = (size_t)n; i; --i)
                to[i-1] = from[i-1];
        } else if (to < from) {
            for (size_t i = 0; i < (size_t)n; ++i)
                to[i] = from[i];
        }
        s->cursor += n;
        if (dst != s)
            dst->cursor += n;
        unlock(b);
        if (read_count)
            *read_count = n;
        if (written_count)
            *written_count = n;
        return 0;
    }
    unlock(b);
    // Keep foreign callbacks outside the block lock.
    Byte buf[1024];
    U64 read = 0, written = 0;
    while (read < n) {
        u32 want = n - read > sizeof buf ? sizeof buf : (u32)(n - read);
        u32 got, put = 0;
        u32 result = read_stream(s, buf, want, &got);
        if (result > 1)
            return result;
        read += got;
        if (read_count)
            *read_count = read;
        if (got) {
            u32 status = dst->methods->write(dst, buf, got, &put);
            if (put > got)
                return WRITE_FAULT;
            written += put;
            if (written_count)
                *written_count = written;
            if (status)
                return status;
            if (put < got)
                return MEDIUM_FULL;
        }
        if (got < want)
            break;
    }
    return 0;
}
static u32 __stdcall commit(Stream *s, u32 flags) {
    (void)s;
    (void)flags;
    return 0; // Direct mode. Data is already visible to every clone.
}
static u32 __stdcall revert(Stream *s) {
    (void)s;
    return 0; // No transaction to roll back.
}
static u32 __stdcall unsupported_region(Stream *s, U64 at, U64 n, u32 mode) {
    (void)s;
    (void)at;
    (void)n;
    (void)mode;
    return BAD_FUNCTION;
}
static u32 __stdcall stat_stream(Stream *s, Stat *out, u32 flags) {
    if (!out)
        return BAD_POINTER;
    if (flags & ~3u)
        return INVALID_ARG;
    lock(s->block);
    size_t size = s->block->size;
    unlock(s->block);
    *out = (Stat){.type = 2, .size = size, .mode = 2};
    return 0;
}
static u32 __stdcall clone_stream(Stream *s, Stream **out) {
    if (!out)
        return BAD_POINTER;
    *out = NULL;
    Stream *copy = allocate(sizeof *copy);
    if (!copy)
        return NO_MEMORY;
    Block *b = s->block;
    lock(b);
    *copy = (Stream){&methods, b, s->cursor, 1};
    ++b->streams;
    unlock(b);
    *out = copy;
    return 0;
}
static const Methods methods = {
    query,   add,    release, read_stream,        write_stream,       seek,        set_size,
    copy_to, commit, revert,  unsupported_region, unsupported_region, stat_stream, clone_stream};

u32 WIN(CreateStreamOnHGlobal, 12) CreateStreamOnHGlobal(void *h, int owned, Stream **out) {
    if (!out)
        return INVALID_ARG;
    *out = NULL;
    Stream *s = allocate(sizeof *s);
    if (!s)
        return NO_MEMORY;
    if (!h && !(h = GlobalAlloc(MOVEABLE, 0))) {
        drop(s);
        return NO_MEMORY;
    }
    Block *b = lookup((Handle)h);
    if (!b || b->streams) {
        if (b)
            unlock(b);
        drop(s);
        return INVALID_ARG;
    }
    b->owned = !!owned;
    b->streams = 1;
    *s = (Stream){&methods, b, 0, 1};
    unlock(b);
    *out = s;
    return 0;
}
u32 WIN(GetHGlobalFromStream, 8) GetHGlobalFromStream(Stream *s, void **out) {
    if (!out)
        return INVALID_ARG;
    *out = NULL;
    if (!s || s->methods != &methods)
        return INVALID_ARG;
    lock(s->block);
    *out = (void *)key(s->block);
    unlock(s->block);
    return 0;
}
