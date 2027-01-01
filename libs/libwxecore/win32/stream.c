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
int __stdcall IsBadReadPtr(const void *, size_t);
size_t __stdcall HeapSize(Handle, u32, const void *);

static void *allocate(size_t n) { return HeapAlloc(GetProcessHeap(), 8, n); }
static void drop(void *p) {
    if (p)
        HeapFree(GetProcessHeap(), 0, p);
}

enum { MOVEABLE = 2, ZEROINIT = 0x40, BLOCKS = 4096 };
typedef struct {
    Handle handle;
    Byte busy;
    Byte *bytes;
    size_t size;
    u32 pins, streams;
    int owned;
#ifdef _M_IX86
    u32 *doc_remaining;
#endif
} Block;
static Block blocks[BLOCKS];
static Handle generation;
static size_t blocks_seen; // Slots from here on have never been used.

// The low bits distinguish handles from aligned fixed memory. A stream
// keeps its slot alive, even if a fixed allocation moves during a resize.
static void lock(Block *b) {
    while (__atomic_test_and_set(&b->busy, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void unlock(Block *b) { __atomic_clear(&b->busy, __ATOMIC_RELEASE); }
static Handle key(Block *b) { return __atomic_load_n(&b->handle, __ATOMIC_ACQUIRE); }
static void publish(Block *b, Handle value) { __atomic_store_n(&b->handle, value, __ATOMIC_RELEASE); }

static Block *find(Handle h) {
    if (h) {
        size_t first = (h & MOVEABLE) ? ((h >> 2) & (BLOCKS - 1)) : 0;
        size_t end = (h & MOVEABLE) ? first + 1 : __atomic_load_n(&blocks_seen, __ATOMIC_ACQUIRE);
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
    return NULL;
}
static Block *lookup(Handle h) {
    Block *b = find(h);
    if (!b) SetLastError(6);
    return b;
}
// Fixed memory needs no handle. As on Windows, the functions for global memory
// also take a pointer from HeapAlloc and the like, which locks to itself.
static int is_pointer(const void *p) { return !((Handle)p & 3) && (Handle)p > 65535 && !IsBadReadPtr(p, 1); }
static size_t heap_block(const void *p) { return is_pointer(p) ? HeapSize(GetProcessHeap(), 0, p) : SIZE_MAX; }
static int refuse(void) {
    SetLastError(6);
    return 0;
}
static void destroy(Block *b) {
    Byte *bytes = b->bytes;
#ifdef _M_IX86
    if (b->doc_remaining) {
        __atomic_fetch_add(b->doc_remaining, b->size, __ATOMIC_RELAXED);
        b->doc_remaining = NULL;
    }
#endif
    b->bytes = NULL;
    b->size = b->pins = b->streams = b->owned = 0;
    publish(b, 0);
    unlock(b);
    drop(bytes);
}

#ifdef _M_X64
// Fixed local memory is a process heap pointer. Do not register it as
// an HGLOBAL: LocalFree also accepts buffers returned by other APIs.
// Movable memory is fixed as well, LocalLock returns the same address.
WIN(LocalAlloc, 8) void *LocalAlloc(u32 flags, size_t n) {
    if (flags & ~(MOVEABLE | ZEROINIT)) {
        SetLastError(50);
        return NULL;
    }
    void *p = HeapAlloc(GetProcessHeap(), flags & ZEROINIT ? 8 : 0, n);
    if (!p)
        SetLastError(8);
    return p;
}

DISPATCH_IMPORT size_t WxeHeapSize(const void *);
WIN(LocalReAlloc, 12) void *LocalReAlloc(void *p, size_t n, u32 flags) {
    if (flags & ~(MOVEABLE | ZEROINIT)) {
        SetLastError(50);
        return NULL;
    }
    size_t old = p ? WxeHeapSize(p) : 0;
    if (!old) {
        SetLastError(6);
        return NULL;
    }
    // With no permission to move a fixed block, retain its existing
    // capacity for smaller requests. The WXE heap always moves on resize.
    if (!(flags & MOVEABLE)) {
        if (n <= old)
            return p;
        SetLastError(8);
        return NULL;
    }
    Byte *next = HeapReAlloc(GetProcessHeap(), 0, p, n ? n : 1);
    if (!next) {
        SetLastError(8);
        return NULL;
    }
    if (flags & ZEROINIT)
        for (size_t i = old; i < n; ++i)
            next[i] = 0;
    return next;
}
#endif

WIN(GlobalAlloc, 8) void *GlobalAlloc(u32 flags, size_t n) {
    // GMEM_DDESHARE (GMEM_SHARE) is ignored on Win32. The allocation
    // remains private to this process, including for legacy wave buffers.
    flags &= ~0x2000u;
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
        size_t seen = __atomic_load_n(&blocks_seen, __ATOMIC_RELAXED);
        while (seen <= i && !__atomic_compare_exchange_n(&blocks_seen, &seen, i + 1, 0, __ATOMIC_RELEASE, __ATOMIC_RELAXED)) {}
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
    Block *b = find((Handle)h);
    if (!b && heap_block(h) != SIZE_MAX)
        return HeapFree(GetProcessHeap(), 0, h) ? NULL : h;
    if (!b) {
        refuse();
        return h;
    }
    if (b->streams) {
        unlock(b);
        SetLastError(212); // ERROR_LOCKED
        return h;
    }
    destroy(b);
    return NULL;
}
WIN(GlobalLock, 4) void *GlobalLock(void *h) {
    Block *b = find((Handle)h);
    if (!b)
        return is_pointer(h) || refuse() ? h : NULL;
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
    Block *b = find((Handle)h);
    if (!b)
        return is_pointer(h) || refuse();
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
    Block *b = find((Handle)h);
    if (!b) {
        const size_t bytes = heap_block(h);
        return bytes != SIZE_MAX ? bytes : (size_t)refuse();
    }
    size_t size = b->size;
    unlock(b);
    return size;
}
u32 WIN(GlobalFlags, 4) GlobalFlags(void *h) {
    Block *b = find((Handle)h);
    if (!b)
        return is_pointer(h) || refuse() ? 0 : 0x8000;
    u32 flags = b->pins | (b->bytes ? 0 : 0x4000);
    unlock(b);
    return flags;
}
WIN(GlobalHandle, 4) void *GlobalHandle(void *p) {
    for (unsigned i = 0; p && i < __atomic_load_n(&blocks_seen, __ATOMIC_ACQUIRE); ++i) {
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
#ifdef _M_IX86
    // Charge growth before the allocation, including CopyTo via clones.
    size_t growth = n > b->size ? n - b->size : 0;
    if (b->doc_remaining && growth) {
        u32 left = __atomic_load_n(b->doc_remaining, __ATOMIC_RELAXED);
        do {
            if (growth > left) return 0;
        } while (!__atomic_compare_exchange_n(b->doc_remaining, &left, left - growth,
                                              0, __ATOMIC_RELAXED, __ATOMIC_RELAXED));
    }
#endif
    Byte *next = NULL;
    if (n || !movable) {
        size_t amount = n ? n : 1;
        next = b->bytes ? HeapReAlloc(GetProcessHeap(), 8, b->bytes, amount) : allocate(amount);
        if (!next) {
#ifdef _M_IX86
            if (b->doc_remaining) __atomic_fetch_add(b->doc_remaining, growth, __ATOMIC_RELAXED);
#endif
            return 0;
        }
    } else
        drop(b->bytes);
    b->bytes = next;
#ifdef _M_IX86
    if (b->doc_remaining && n < b->size)
        __atomic_fetch_add(b->doc_remaining, b->size - n, __ATOMIC_RELAXED);
#endif
    b->size = n;
    if (!movable)
        publish(b, (Handle)next);
    return 1;
}
WIN(GlobalReAlloc, 12) void *GlobalReAlloc(void *h, size_t n, u32 flags) {
    // GMEM_NOCOMPACT, NODISCARD, LOWER, DDESHARE and NOTIFY have no effect.
    if (flags & ~(MOVEABLE | ZEROINIT | 0x7030)) {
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
static const Methods cursor_methods;
#endif
int wxe_write_image(void *stream, const Byte *data, u32 length) {
    Stream *s = stream;
    if (!s || !s->methods || !s->methods->write)
        return 2;
    while (length) {
        u32 n = 0;
        if (s->methods->write(s, data, length, &n) || !n || n > length)
            return 1;
        data += n;
        length -= n;
    }
    return 0;
}

// GDI+ accepts arbitrary seekable IStream implementations. Read through
// the COM interface and restore the caller's position on all paths.
int wxe_read_image(void *stream, Byte **bytes, u32 *size) {
    Stream *s = stream;
    U64 saved, length;
    if (!s || !s->methods || !s->methods->read || !s->methods->seek)
        return 2;
    if (s->methods->seek(s, 0, 1, &saved) || saved > INT64_MAX)
        return 1;
    Byte *data = NULL;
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
          (id[0] == 0x0c733a30 && id[1] == 0x11ce2a1c && id[2] == 0xaa00e5ad && id[3] == 0x3d774400) ||
          // IAgileObject has no methods. The lock of the block admits any thread.
          (s->methods == &methods && id[0] == 0x94ea2b94 && id[1] == 0x49e0e9cc && id[2] == 0x64eeffc0 &&
           id[3] == 0x905b8fca)))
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
static u32 copy_bytes(Stream *s, Stream *dst, U64 n, U64 *read_count, U64 *written_count) {
    // Keep foreign callbacks outside the block lock.
    Byte buf[1024];
    U64 read = 0, written = 0;
    while (read < n) {
        u32 want = n - read > sizeof buf ? sizeof buf : (u32)(n - read);
        u32 got, put = 0;
        u32 result = s->methods->read(s, buf, want, &got);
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
    int internal = dst->methods == &methods;
#ifdef _M_IX86
    internal |= dst->methods == &cursor_methods;
#endif
    if (n && internal && dst->block == b) {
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
    return copy_bytes(s, dst, n, read_count, written_count);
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
// SHLWAPI ordinal 12 owns a copy of the input. Reuse the seekable OLE
// memory stream, whose final Release frees the backing block.
WIN(SHCreateMemStream, 8) Stream *SHCreateMemStream(const Byte *data, u32 count) {
    Stream *s;
    if (CreateStreamOnHGlobal(NULL, 1, &s)) return NULL;
    if (data && count && (write_stream(s, data, count, NULL) || seek(s, 0, 0, NULL))) {
        release(s);
        return NULL;
    }
    return s;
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

// A clone shares the native handle and its share reservation. Logical
// cursors are independent. Serialize seek + I/O, never foreign COM calls.
DISPATCH_IMPORT Handle __stdcall CreateFileW(const u16 *, u32, u32, const u32 *, u32, u32, Handle);
DISPATCH_IMPORT int __stdcall CloseHandle(Handle);
DISPATCH_IMPORT int __stdcall ReadFile(Handle, void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall WriteFile(Handle, const void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall GetFileSizeEx(Handle, int64_t *);
DISPATCH_IMPORT int __stdcall SetFilePointerEx(Handle, int64_t, int64_t *, u32);
DISPATCH_IMPORT int __stdcall SetEndOfFile(Handle);
DISPATCH_IMPORT int __stdcall FlushFileBuffers(Handle);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);

typedef struct {
    Block shared;
    u32 mode;
    size_t name_bytes;
    u16 name[];
} Disk;
static const Methods disk_methods;
static Disk *disk(Stream *s) { return (Disk *)s->block; }
static u32 io_error(void) {
    u32 e = GetLastError();
    return e ? 0x80070000u | (e & 0xffff) : 0x80004005u;
}
static u32 __stdcall disk_release(Stream *s) {
    u32 refs = __atomic_sub_fetch(&s->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        Block *b = s->block;
        if (!__atomic_sub_fetch(&b->streams, 1, __ATOMIC_ACQ_REL)) {
            CloseHandle(b->handle);
            drop(b);
        }
        drop(s);
    }
    return refs;
}
static u32 disk_transfer(Stream *s, void *data, u32 n, u32 *done, int writing) {
    if (done)
        *done = 0;
    if (!data && n)
        return BAD_POINTER;
    if ((disk(s)->mode & 3) == (writing ? 0 : 1))
        return 0x80030005u;
    Block *b = s->block;
    lock(b);
    u32 result = 0, total = 0;
    if (n && !SetFilePointerEx(b->handle, s->cursor, NULL, 0))
        result = BAD_FUNCTION;
    while (!result && total < n) {
        u32 want = n - total, moved = 0;
        if (want > 1024 * 1024)
            want = 1024 * 1024;
        Byte *ptr = (Byte *)data + total;
        if (!(writing ? WriteFile(b->handle, ptr, want, &moved, NULL)
                      : ReadFile(b->handle, ptr, want, &moved, NULL))) {
            result = io_error();
            break;
        }
        total += moved;
        s->cursor += moved;
        if (moved < want)
            result = writing ? MEDIUM_FULL : 1;
    }
    unlock(b);
    if (done)
        *done = total;
    return result;
}
static u32 __stdcall disk_read(Stream *s, void *p, u32 n, u32 *done) { return disk_transfer(s,p,n,done,0); }
static u32 __stdcall disk_write(Stream *s, const void *p, u32 n, u32 *done) {
    return disk_transfer(s,(void *)p,n,done,1);
}
static u32 __stdcall disk_seek(Stream *s, int64_t delta, u32 origin, U64 *pos) {
    Block *b = s->block;
    lock(b);
    int64_t end = 0;
    if (origin > 2 || (origin == 2 && !GetFileSizeEx(b->handle, &end))) {
        unlock(b);
        return BAD_FUNCTION;
    }
    U64 base = origin == 2 ? (U64)end : origin == 1 ? s->cursor : 0;
    U64 next = base + (U64)delta;
    if (next > INT64_MAX) {
        unlock(b);
        return BAD_FUNCTION;
    }
    s->cursor = next;
    if (pos)
        *pos = next;
    unlock(b);
    return 0;
}
static u32 __stdcall disk_resize(Stream *s, U64 size) {
    if (!(disk(s)->mode & 3))
        return 0x80030005u;
    Block *b = s->block;
    lock(b);
    int ok = size <= UINT32_MAX && SetFilePointerEx(b->handle,size,NULL,0) && SetEndOfFile(b->handle);
    unlock(b);
    return ok ? 0 : MEDIUM_FULL;
}
static u32 __stdcall disk_stat(Stream *s, Stat *out, u32 flags) {
    if (!out || (flags & ~3u))
        return INVALID_ARG;
    int64_t size;
    Disk *d = disk(s);
    if (!GetFileSizeEx(d->shared.handle, &size))
        return io_error();
    *out = (Stat){.type = 2, .size = size, .mode = d->mode};
    if (!(flags & 1)) {
        out->name = allocate(d->name_bytes);
        if (!out->name)
            return NO_MEMORY;
        __builtin_memcpy(out->name, d->name, d->name_bytes);
    }
    return 0;
}
static u32 __stdcall disk_copy(Stream *s, Stream *dst, U64 n, U64 *read, U64 *written) {
    if (read)
        *read = 0;
    if (written)
        *written = 0;
    if (!dst)
        return BAD_POINTER;
    Stat info;
    U64 pos;
    if (disk_stat(s,&info,1) || disk_seek(s,0,1,&pos))
        return BAD_FUNCTION;
    U64 available = pos < info.size ? info.size - pos : 0;
    return copy_bytes(s,dst,n < available ? n : available,read,written);
}
static u32 __stdcall disk_commit(Stream *s, u32 flags) {
    (void)flags;
    return !(disk(s)->mode & 3) || FlushFileBuffers(s->block->handle) ? 0 : io_error();
}
static u32 __stdcall disk_clone(Stream *s, Stream **out) {
    if (!out)
        return BAD_POINTER;
    *out = allocate(sizeof(Stream));
    if (!*out)
        return NO_MEMORY;
    lock(s->block);
    **out = (Stream){&disk_methods,s->block,s->cursor,1};
    __atomic_add_fetch(&s->block->streams,1,__ATOMIC_RELAXED);
    unlock(s->block);
    return 0;
}
static const Methods disk_methods = {
    query, add, disk_release, disk_read, disk_write, disk_seek, disk_resize,
    disk_copy, disk_commit, revert, unsupported_region, unsupported_region, disk_stat, disk_clone};

int wxe_finish_image_file(Stream *s, int commit) {
    int error = commit && s->methods->commit(s, 0);
    s->methods->release(s);
    return error;
}

u32 WIN(SHCreateStreamOnFileEx, 24)
SHCreateStreamOnFileEx(const u16 *name, u32 mode, u32 attrs, int create, Stream *tmpl, Stream **out) {
    if (!out)
        return INVALID_ARG;
    *out = NULL;
    if (!name || !*name || tmpl || (mode & 3) == 3 || (mode & ~0x1073u))
        return INVALID_ARG;
    u32 share;
    switch (mode & 0x70) {
    case 0:
    case 0x10: share = 0; break;
    case 0x20: share = 1; break;
    case 0x30: share = 2; break;
    case 0x40: share = 3; break;
    default: return INVALID_ARG;
    }
    size_t chars = 0;
    while (chars < 32768 && name[chars])
        ++chars;
    if (chars == 32768)
        return INVALID_ARG;
    size_t bytes = (chars+1)*sizeof(u16);
    Disk *d = allocate(sizeof *d + bytes);
    Stream *s = allocate(sizeof *s);
    if (!d || !s) {
        drop(d);
        drop(s);
        return NO_MEMORY;
    }
    u32 access = (mode & 3) == 2 ? 0xc0000000 : (mode & 1) ? 0x40000000 : 0x80000000;
    u32 disposition = (mode & 0x1000) ? 2 : create ? 1 : 3;
    Handle h = CreateFileW(name,access,share,NULL,disposition,attrs,0);
    if (h == UINTPTR_MAX) {
        u32 hr = io_error();
        drop(s);
        drop(d);
        return hr;
    }
    d->shared.handle = h;
    d->shared.streams = 1;
    d->mode = mode;
    d->name_bytes = bytes;
    __builtin_memcpy(d->name,name,bytes);
    *s = (Stream){&disk_methods,&d->shared,0,1};
    *out = s;
    return 0;
}

#ifndef _M_IX86
// SHCore WinRT projection. Keep the original COM object alive and use its
// public vtable even when the caller supplied its own IStream implementation.
typedef struct {
    void *const *v;
    u32 refs;
    Stream *source;
} RandomStream;
static void *const random_methods[15];
static const u32 random_iid[4] = {0x905a0fe1, 0x11dfbc53, 0x1e00498c, 0xda86c64f};
static const u32 inspectable_iid[4] = {0xaf86e2e0, 0x4c6ab12d, 0xaad75a9c, 0x901e1065};
static const u32 unknown_iid[4] = {0, 0, 0xc0, 0x46000000};
static int matches_iid(const void *which, const u32 iid[4]) {
    u32 a[4];
    __builtin_memcpy(a, which, sizeof a);
    return a[0] == iid[0] && a[1] == iid[1] && a[2] == iid[2] && a[3] == iid[3];
}
static u32 random_add(RandomStream *r) { return __atomic_add_fetch(&r->refs, 1, __ATOMIC_RELAXED); }
static u32 random_release(RandomStream *r) {
    u32 n = __atomic_sub_fetch(&r->refs, 1, __ATOMIC_ACQ_REL);
    if (!n) {
        r->source->methods->release(r->source);
        drop(r);
    }
    return n;
}
static u32 random_query(RandomStream *r, const void *iid, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    if (!iid)
        return POINTER;
    if (!matches_iid(iid, random_iid) && !matches_iid(iid, unknown_iid) && !matches_iid(iid, inspectable_iid))
        return NO_INTERFACE;
    random_add(r);
    *out = r;
    return 0;
}
static u32 random_ids(RandomStream *r, u32 *count, void **out) {
    if (!out || !count)
        return POINTER;
    // CoTaskMemFree in WXE Win64 uses the process heap.
    *count = 0;
    *out = allocate(sizeof random_iid);
    if (!*out)
        return NO_MEMORY;
    __builtin_memcpy(*out, random_iid, sizeof random_iid);
    *count = 1;
    return 0;
}
u32 __stdcall WindowsCreateString(const u16 *, u32, void **);
static u32 random_name(RandomStream *r, void **out) {
    static const u16 name[] = L"Windows.Storage.Streams.RandomAccessStreamOverStream";
    return WindowsCreateString(name, sizeof(name) / sizeof(*name) - 1, out);
}
static u32 random_trust(RandomStream *r, u32 *level) {
    if (!level)
        return POINTER;
    *level = 0;
    return 0;
}
static u32 random_size(RandomStream *r, U64 *out) {
    if (!out)
        return POINTER;
    Stat info = {0};
    u32 hr = r->source->methods->stat(r->source, &info, 1);
    *out = info.size;
    return hr;
}
static u32 random_resize(RandomStream *r, U64 size) {
    return r->source->methods->set_size(r->source, size);
}
static u32 random_substream(RandomStream *r, U64 position, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    return 0x80004001; // Asynchronous WinRT input/output streams are not implemented.
}
static u32 random_position(RandomStream *r, U64 *out) {
    return out ? r->source->methods->seek(r->source, 0, 1, out) : POINTER;
}
static u32 random_seek(RandomStream *r, U64 position) {
    return position > INT64_MAX ? INVALID_ARG : r->source->methods->seek(r->source, position, 0, NULL);
}
static u32 random_access(RandomStream *r, Byte *out, u32 denied_mode) {
    if (!out)
        return POINTER;
    Stat info = {0};
    u32 hr = r->source->methods->stat(r->source, &info, 1);
    *out = !hr && (info.mode & 3) != denied_mode;
    return hr;
}
static u32 random_readable(RandomStream *r, Byte *out) { return random_access(r, out, 1); }
static u32 random_writable(RandomStream *r, Byte *out) { return random_access(r, out, 0); }

u32 WIN(CreateRandomAccessStreamOverStream, 16)
CreateRandomAccessStreamOverStream(Stream *s, u32 options, const void *iid, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    if (!s || !iid)
        return POINTER;
    if (options)
        return options == 1 ? 0x80004001 : INVALID_ARG;
    RandomStream *r = allocate(sizeof *r);
    if (!r)
        return NO_MEMORY;
    s->methods->add(s);
    *r = (RandomStream){random_methods, 1, s};
    u32 hr = random_query(r, iid, out);
    random_release(r);
    return hr;
}
static u32 random_clone(RandomStream *r, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    Stream *copy = NULL;
    u32 hr = r->source->methods->clone(r->source, &copy);
    if (hr)
        return hr;
    hr = CreateRandomAccessStreamOverStream(copy, 0, random_iid, out);
    copy->methods->release(copy);
    return hr;
}
static void *const random_methods[15] = {
    random_query, random_add, random_release, random_ids, random_name, random_trust,
    random_size, random_resize, random_substream, random_substream, random_position,
    random_seek, random_clone, random_readable, random_writable
};
u32 WIN(CreateStreamOverRandomAccessStream, 12)
CreateStreamOverRandomAccessStream(RandomStream *r, const void *iid, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    if (!r || !iid)
        return POINTER;
    if (r->v != random_methods)
        return NO_INTERFACE;
    return r->source->methods->query(r->source, iid, out);
}
#endif

#ifdef _M_IX86
#include "docfile.h"
#endif
