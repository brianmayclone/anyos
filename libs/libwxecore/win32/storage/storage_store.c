// SPDX-License-Identifier: MIT
// Where the bytes of a compound file are: a file, or an ILockBytes object.
#include "storage_com.h"

u32 __stdcall SHCreateStreamOnFileEx(const u16 *, u32, u32, int, ComStream *, ComStream **);
u32 __stdcall CreateStreamOnHGlobal(void *, int, ComStream **);
u32 __stdcall GetHGlobalFromStream(ComStream *, void **);
DISPATCH_IMPORT int __stdcall DeleteFileW(const u16 *);
DISPATCH_IMPORT u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);

int stg_is_id(const void *iid, u32 first, u32 second, u32 third, u32 fourth) {
    u32 id[4];
    __builtin_memcpy(id, iid, sizeof id);
    return id[0] == first && id[1] == second && id[2] == third && id[3] == fourth;
}

#ifdef _M_X64
typedef struct {
    StgStore store;
    ComStream *file;
    int temporary;
    u16 path[];
} FileStore;

static u32 file_read(StgStore *s, u64 at, void *out, u32 n, u32 *done) {
    ComStream *f = ((FileStore *)s)->file;
    *done = 0;
    u32 hr = f->v->seek(f, (int64_t)at, 0, NULL);
    return hr ? STG_E_SEEK : f->v->read(f, out, n, done) & 0x80000000u ? STG_E_READ : 0;
}
static u32 file_write(StgStore *s, u64 at, const void *in, u32 n) {
    ComStream *f = ((FileStore *)s)->file;
    u32 done = 0, hr = f->v->seek(f, (int64_t)at, 0, NULL);
    if (hr) return STG_E_SEEK;
    hr = f->v->write(f, in, n, &done);
    return hr == 0x80070070 || hr == STG_E_FULL ? STG_E_FULL : hr || done != n ? STG_E_WRITE : 0;
}
static u32 file_size(StgStore *s, u64 *out) {
    ComStream *f = ((FileStore *)s)->file;
    return f->v->seek(f, 0, 2, out) ? STG_E_SEEK : 0;
}
static u32 file_resize(StgStore *s, u64 size) {
    ComStream *f = ((FileStore *)s)->file;
    return f->v->resize(f, size) ? STG_E_FULL : 0;
}
static u32 file_flush(StgStore *s) {
    ComStream *f = ((FileStore *)s)->file;
    return f->v->commit(f, 0) ? STG_E_WRITE : 0;
}
static void file_close(StgStore *s) {
    FileStore *f = (FileStore *)s;
    f->file->v->release(f->file);
    if (f->temporary) DeleteFileW(f->path);
    stg_free(f);
}
static const StgStore file_store = {file_read, file_write, file_size, file_resize, file_flush, file_close};

static u32 file_error(u32 hr) {
    switch (hr) {
    case 0x80070002: return STG_E_FILENOTFOUND;
    case 0x80070003: return 0x80030003; // STG_E_PATHNOTFOUND
    case 0x80070005: return STG_E_ACCESSDENIED;
    case 0x80070020: return 0x80030020; // STG_E_SHAREVIOLATION
    case 0x80070021: return 0x80030021; // STG_E_LOCKVIOLATION
    case 0x80070050:
    case 0x800700b7: return STG_E_EXISTS;
    case 0x80070070: return STG_E_FULL;
    case 0x8007000e:
    case 0x80070008: return STG_E_NOMEM;
    case 0x8007007b:
    case 0x800700a1: return STG_E_NAME;
    }
    return hr;
}
u32 stg_store_file(const u16 *path, u32 mode, int create, StgStore **out) {
    u32 room = GetFullPathNameW(path, 0, NULL, NULL);
    if (!room) return STG_E_NAME;
    FileStore *f = stg_alloc(sizeof *f + ((size_t)room + 1) * sizeof(u16));
    if (!f) return STG_E_NOMEM;
    GetFullPathNameW(path, room + 1, f->path, NULL);
    // What is written must also be read again.
    u32 access = mode & STGM_ACCESS ? STGM_READWRITE : 0, flags = access | (mode & STGM_SHARE);
    u32 hr = SHCreateStreamOnFileEx(f->path, flags | (create ? mode & STGM_CREATE : 0), 0x80, create, NULL, &f->file);
    if (hr) {
        stg_free(f);
        return file_error(hr);
    }
    f->store = file_store;
    f->temporary = !!(mode & STGM_DELETEONRELEASE);
    *out = &f->store;
    return 0;
}
const u16 *stg_store_name(StgStore *s) { return s->read == file_read ? ((FileStore *)s)->path : NULL; }

#else
// On PE32 this module only receives anonymous byte stores.
const u16 *stg_store_name(StgStore *s) { (void)s; return NULL; }
#endif

typedef struct {
    StgStore store;
    LockBytes *bytes;
} BytesStore;

static u32 bytes_read(StgStore *s, u64 at, void *out, u32 n, u32 *done) {
    LockBytes *b = ((BytesStore *)s)->bytes;
    *done = 0;
    return b->v->read(b, at, out, n, done);
}
static u32 bytes_write(StgStore *s, u64 at, const void *in, u32 n) {
    LockBytes *b = ((BytesStore *)s)->bytes;
    u32 done = 0, hr = b->v->write(b, at, in, n, &done);
    return hr ? hr : done == n ? 0 : STG_E_WRITE;
}
static u32 bytes_size(StgStore *s, u64 *out) {
    LockBytes *b = ((BytesStore *)s)->bytes;
    StorageStat stat = {0};
    u32 hr = b->v->stat(b, &stat, 1);
    *out = stat.size;
    return hr;
}
static u32 bytes_resize(StgStore *s, u64 size) {
    LockBytes *b = ((BytesStore *)s)->bytes;
    return b->v->resize(b, size);
}
static u32 bytes_flush(StgStore *s) {
    LockBytes *b = ((BytesStore *)s)->bytes;
    return b->v->flush(b);
}
static void bytes_close(StgStore *s) {
    LockBytes *b = ((BytesStore *)s)->bytes;
    b->v->release(b);
    stg_free(s);
}
u32 stg_store_bytes(LockBytes *b, StgStore **out) {
    BytesStore *s = stg_alloc(sizeof *s);
    if (!s) return STG_E_NOMEM;
    s->store = (StgStore){bytes_read, bytes_write, bytes_size, bytes_resize, bytes_flush, bytes_close};
    s->bytes = b;
    b->v->add(b);
    *out = &s->store;
    return 0;
}

// ILockBytes on global memory. The stream on this memory does the work; its
// position is set and used under the lock.
typedef struct {
    LockBytes base;
    u32 refs;
    char busy;
    ComStream *stream;
} MemoryBytes;
static const struct LockBytesMethods memory_methods;

static u32 __stdcall memory_query(LockBytes *b, const void *iid, void **out) {
    if (!out) return STG_E_BADPTR;
    *out = NULL;
    if (!iid || (!stg_is_ole_id(iid, 0) && !stg_is_ole_id(iid, 0xa))) return E_NO_INTERFACE;
    b->v->add(b);
    *out = b;
    return 0;
}
static u32 __stdcall memory_add(LockBytes *b) { return __atomic_add_fetch(&((MemoryBytes *)b)->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall memory_release(LockBytes *b) {
    MemoryBytes *m = (MemoryBytes *)b;
    u32 n = __atomic_sub_fetch(&m->refs, 1, __ATOMIC_ACQ_REL);
    if (!n) {
        m->stream->v->release(m->stream);
        stg_free(m);
    }
    return n;
}
static ComStream *memory_lock(LockBytes *b) {
    MemoryBytes *m = (MemoryBytes *)b;
    while (__atomic_test_and_set(&m->busy, __ATOMIC_ACQUIRE)) Sleep(0);
    return m->stream;
}
static u32 memory_unlock(LockBytes *b, u32 hr) {
    __atomic_clear(&((MemoryBytes *)b)->busy, __ATOMIC_RELEASE);
    return hr;
}
static u32 __stdcall memory_read(LockBytes *b, u64 at, void *out, u32 n, u32 *done) {
    u32 got = 0;
    ComStream *s = memory_lock(b);
    u32 hr = s->v->seek(s, (int64_t)at, 0, NULL);
    if (!hr) hr = s->v->read(s, out, n, &got);
    if (done) *done = got;
    return memory_unlock(b, hr & 0x80000000u ? hr : 0);
}
static u32 __stdcall memory_write(LockBytes *b, u64 at, const void *in, u32 n, u32 *done) {
    u32 put = 0;
    ComStream *s = memory_lock(b);
    u32 hr = s->v->seek(s, (int64_t)at, 0, NULL);
    if (!hr) hr = s->v->write(s, in, n, &put);
    if (done) *done = put;
    return memory_unlock(b, hr);
}
static u32 __stdcall memory_flush(LockBytes *b) { (void)b; return 0; }
static u32 __stdcall memory_resize(LockBytes *b, u64 size) {
    ComStream *s = memory_lock(b);
    return memory_unlock(b, s->v->resize(s, size));
}
static u32 __stdcall memory_region(LockBytes *b, u64 at, u64 n, u32 kind) {
    (void)b; (void)at; (void)n; (void)kind;
    return STG_E_UNIMPLEMENTED;
}
static u32 __stdcall memory_stat(LockBytes *b, StorageStat *out, u32 flags) {
    ComStream *s = memory_lock(b);
    u32 hr = memory_unlock(b, s->v->stat(s, out, flags));
    if (!hr) {
        out->type = 3; // STGTY_LOCKBYTES
        out->mode = STGM_READWRITE;
    }
    return hr;
}
static const struct LockBytesMethods memory_methods = {
    memory_query, memory_add, memory_release, memory_read, memory_write, memory_flush, memory_resize,
    memory_region, memory_region, memory_stat
};
u32 WIN(CreateILockBytesOnHGlobal, 12) CreateILockBytesOnHGlobal(void *memory, int owned, LockBytes **out) {
    if (!out) return 0x80070057;
    *out = NULL;
    MemoryBytes *m = stg_alloc(sizeof *m);
    if (!m) return 0x8007000e;
    u32 hr = CreateStreamOnHGlobal(memory, owned, &m->stream);
    if (hr) {
        stg_free(m);
        return hr;
    }
    m->base.v = &memory_methods;
    m->refs = 1;
    *out = &m->base;
    return 0;
}
u32 WIN(GetHGlobalFromILockBytes, 8) GetHGlobalFromILockBytes(LockBytes *b, void **out) {
    if (!out) return 0x80070057;
    *out = NULL;
    if (!b || b->v != &memory_methods) return 0x80070057;
    return GetHGlobalFromStream(((MemoryBytes *)b)->stream, out);
}
