// SPDX-License-Identifier: MIT
// Same OLE vtable probe in PE32 and PE32+. No platform headers required.
#pragma once
#include <stdint.h>
#include <stddef.h>

typedef struct MemoryStream MemoryStream;
typedef struct {
    void *name;
    uint32_t type;
    uint64_t size;
    uint32_t times[6], mode, locks, clsid[4], state, reserved;
} StreamStat;
#define METHOD(name, ...) uint32_t(__stdcall *name)(MemoryStream *, __VA_ARGS__)
struct MemoryStream {
    const struct {
        METHOD(query, const void *, void **);
        uint32_t(__stdcall *add)(MemoryStream *);
        uint32_t(__stdcall *release)(MemoryStream *);
        METHOD(read, void *, uint32_t, uint32_t *);
        METHOD(write, const void *, uint32_t, uint32_t *);
        METHOD(seek, int64_t, uint32_t, uint64_t *);
        METHOD(set_size, uint64_t);
        METHOD(copy, MemoryStream *, uint64_t, uint64_t *, uint64_t *);
        METHOD(commit, uint32_t);
        uint32_t(__stdcall *revert)(MemoryStream *);
        METHOD(lock, uint64_t, uint64_t, uint32_t);
        METHOD(unlock, uint64_t, uint64_t, uint32_t);
        METHOD(stat, StreamStat *, uint32_t);
        METHOD(clone, MemoryStream **);
    } *v;
};
#undef METHOD

#define STREAM_API __declspec(dllimport) __stdcall
STREAM_API void *GlobalAlloc(uint32_t, size_t);
STREAM_API void *GlobalReAlloc(void *, size_t, uint32_t);
STREAM_API void *GlobalLock(void *);
STREAM_API int GlobalUnlock(void *);
STREAM_API size_t GlobalSize(void *);
STREAM_API uint32_t GlobalFlags(void *);
STREAM_API void *GlobalHandle(void *);
STREAM_API void *GlobalFree(void *);
STREAM_API uint32_t CreateStreamOnHGlobal(void *, int, MemoryStream **);
STREAM_API uint32_t GetHGlobalFromStream(MemoryStream *, void **);
#undef STREAM_API

static int test_memory_stream(void) {
    MemoryStream *a, *b, *dst;
    void *wave = GlobalAlloc(0x2002, 65536);
    if (!wave || !GlobalLock(wave) || GlobalSize(wave) != 65536 ||
        GlobalUnlock(wave) || GetLastError() || GlobalFree(wave))
        return 2822;
    void *handle = GlobalAlloc(0x42, 3);
    char *raw = GlobalLock(handle);
    if (!raw || GlobalHandle(raw) != handle || GlobalFlags(handle) != 1 || raw[0] || raw[2] ||
        GlobalLock(handle) != raw || !GlobalUnlock(handle))
        return 101;
    raw[0] = 'A';
    raw[1] = 'B';
    raw[2] = 'C';
    if (GlobalUnlock(handle) || GetLastError() || GlobalSize(handle) != 3 ||
        CreateStreamOnHGlobal(handle, 0, &a))
        return 102;

    static const uint32_t id[4] = {12, 0, 0xc0, 0x46000000};
    static const uint32_t unknown[4] = {33, 0, 0xc0, 0x46000000};
    void *q;
    if (a->v->query(a, id, &q) || q != a || a->v->release(a) != 1 ||
        a->v->query(a, unknown, &q) != 0x80004002u || q)
        return 103;
    char data[20];
    uint32_t n = 90;
    if (a->v->read(a, data, 2, &n) || n != 2 || data[0] != 'A' || data[1] != 'B' || a->v->clone(a, &b) ||
        !b || b == a || b->v->write(b, "cd", 2, &n) || n != 2 || a->v->read(a, data, 9, &n) != 1 || n != 2 ||
        data[0] != 'c' || data[1] != 'd')
        return 104;
    uint64_t pos;
    if (b->v->seek(b, -5, 2, &pos) != 0x80030001u || b->v->seek(b, 0, 1, &pos) || pos != 4 ||
        b->v->seek(b, 2, 2, &pos) || pos != 6 || b->v->write(b, "!", 1, 0) || a->v->read(a, data, 3, 0) ||
        data[0] || data[1] || data[2] != '!')
        return 105;
    StreamStat stat;
    if (a->v->stat(a, &stat, 1) || stat.type != 2 || stat.size != 7 || stat.name || stat.locks ||
        stat.mode != 2 || a->v->set_size(a, UINT64_MAX) != 0x80030070u ||
        a->v->lock(a, 0, 1, 1) != 0x80030001u || a->v->commit(a, 0))
        return 106;
    if (a->v->release(a) || GlobalFree(handle) != handle || GlobalSize(handle) != 7 ||
        b->v->seek(b, 0, 0, 0) || CreateStreamOnHGlobal(0, 1, &dst))
        return 107;
    uint64_t read_count, write_count;
    if (b->v->copy(b, dst, UINT64_MAX, &read_count, &write_count) || read_count != 7 || write_count != 7 ||
        GetHGlobalFromStream(dst, &q) || !q || GlobalSize(q) != 7 || dst->v->seek(dst, 0, 0, 0) ||
        dst->v->read(dst, data, 7, 0) || data[0] != 'A' || data[6] != '!')
        return 108;
    if (dst->v->set_size(dst, 2) || dst->v->seek(dst, 0, 1, &pos) || pos != 7 || dst->v->clone(dst, &a) ||
        dst->v->release(dst) || GlobalSize(q) != 2 || a->v->release(a) || GlobalFlags(q) != 0x8000 ||
        GlobalLock(q))
        return 109;
    if (b->v->release(b) || GlobalReAlloc(handle, 9, 0x42) != handle || GlobalSize(handle) != 9 ||
        !(raw = GlobalLock(handle)) || raw[2] != 'c' || raw[6] != '!' || raw[8] || GlobalUnlock(handle) ||
        GlobalFree(handle))
        return 110;
    raw = GlobalAlloc(0, 3);
    if (!raw || GlobalLock(raw) != raw || !GlobalUnlock(raw) || CreateStreamOnHGlobal(raw, 0, &a) ||
        a->v->write(a, "Test", 4, &n) || GetHGlobalFromStream(a, &q) || !q || a->v->release(a) ||
        ((char *)q)[3] != 't' || GlobalFree(q))
        return 111;
    // Cross the copy buffer boundary and grow the source through a clone.
    if (CreateStreamOnHGlobal(0, 1, &a) || a->v->set_size(a, 2048) || a->v->clone(a, &b) ||
        a->v->seek(a, 1024, 0, 0) || a->v->write(a, "Z", 1, 0) || a->v->seek(a, 0, 0, 0) ||
        b->v->seek(b, 1, 0, 0) || a->v->copy(a, b, UINT64_MAX, &read_count, &write_count) ||
        read_count != 2048 || write_count != 2048 || b->v->stat(b, &stat, 1) || stat.size != 2049 ||
        b->v->seek(b, 1025, 0, 0) || b->v->read(b, data, 1, 0) || data[0] != 'Z' ||
        b->v->release(b) || a->v->release(a))
        return 112;
    return 0;
}
