// SPDX-License-Identifier: MIT
#include "msix_archive.h"
#include "package_inventory.h"
#include <bearssl_hash.h>
#define Z_SOLO
#include "../../../third_party/libgit2/deps/zlib/zlib.h"
#ifdef _M_IX86
#define SYSTEM
#else
#define SYSTEM __declspec(dllimport)
#endif
SYSTEM uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, void *, u32, u32, uintptr_t);
SYSTEM int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
SYSTEM int __stdcall SetFilePointerEx(uintptr_t, int64_t, int64_t *, u32);
SYSTEM int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
SYSTEM int __stdcall CloseHandle(uintptr_t);
SYSTEM u32 __stdcall GetLastError(void);
SYSTEM int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
enum { LOCAL = 30, CENTRAL = 46, END = 22, END64 = 56, LOCATOR = 20, INPUT = 262144,
       TAIL_LIMIT = 64 << 20, COUNT_LIMIT = 262144 };

static u32 get16(const u8 *p) { return p[0] | (u32)p[1] << 8; }
static u32 get32(const u8 *p) { return get16(p) | get16(p + 2) << 16; }
static uint64_t get64(const u8 *p) { return get32(p) | (uint64_t)get32(p + 4) << 32; }
static void put32(u8 *p, u32 v) { for (u32 i = 0; i < 4; ++i) p[i] = (u8)(v >> i * 8); }
static void put64(u8 *p, uint64_t v) { put32(p, (u32)v); put32(p + 4, (u32)(v >> 32)); }

static int read_at(MsixArchive *a, uint64_t at, void *out, u32 bytes) {
    if (at > a->size || bytes > a->size - at || !SetFilePointerEx(a->file, (int64_t)at, NULL, 0))
        return 0;
    for (u32 done = 0, got; done < bytes; done += got)
        if (!ReadFile(a->file, (u8 *)out + done, bytes - done, &got, NULL) || !got)
            return 0;
    return 1;
}
static int hex(u8 c) {
    return c >= '0' && c <= '9' ? c - '0' : c >= 'A' && c <= 'F' ? c - 'A' + 10 : c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
}
// A relative path of plain components. Part names are percent-encoded UTF-8.
static u32 decode_name(const u8 *raw, u32 n, u16 *out) {
    u8 text[1024];
    u32 used = 0;
    if (!n || n > sizeof text)
        return 0;
    for (u32 i = 0; i < n; ++i) {
        u8 c = raw[i];
        if (c == '%') {
            if (i + 2 >= n || hex(raw[i + 1]) < 0 || hex(raw[i + 2]) < 0)
                return 0;
            c = (u8)(hex(raw[i + 1]) << 4 | hex(raw[i + 2]));
            i += 2;
        }
        text[used++] = c;
    }
    int units = MultiByteToWideChar(65001, 8, (const char *)text, (int)used, out, (int)used);
    if (units <= 0)
        return 0;
    for (int i = 0, start = 0; i <= units; ++i) {
        u16 c = i < units ? out[i] : '/';
        if (c == '/') {
            // No empty component, and none that ends in a dot or a space.
            if (i == start || out[i - 1] == '.' || out[i - 1] == ' ')
                return 0;
            start = i + 1;
            if (i < units)
                out[i] = '\\';
        } else if (c < 32 || c == '<' || c == '>' || c == ':' || c == '"' || c == '\\' || c == '|' || c == '?' || c == '*') {
            return 0;
        }
    }
    out[units] = 0;
    return (u32)units + 1;
}
// Sizes and the offset may be in the ZIP64 field, in this order.
static int wide(const u8 *extra, u32 n, MsixEntry *e) {
    uint64_t *fields[] = {&e->size, &e->packed, &e->offset};
    while (n >= 4) {
        u32 id = get16(extra), length = get16(extra + 2);
        if (length > n - 4)
            return 0;
        if (id == 1) {
            const u8 *p = extra + 4;
            for (u32 i = 0; i < 3; ++i) {
                if (*fields[i] != UINT32_MAX)
                    continue;
                if (length < 8)
                    return 0;
                *fields[i] = get64(p);
                p += 8;
                length -= 8;
            }
            return 1;
        }
        extra += 4 + length;
        n -= 4 + length;
    }
    return e->size != UINT32_MAX && e->packed != UINT32_MAX && e->offset != UINT32_MAX;
}
static u32 record_size(const u8 *p) { return CENTRAL + get16(p + 28) + get16(p + 30) + get16(p + 32); }

static u32 read_directory(MsixArchive *a) {
    u8 end[END], info[END64 + LOCATOR];
    if (a->size < END || !read_at(a, a->size - END, end, END) || get32(end) != 0x06054b50 || get16(end + 20) ||
        get32(end + 4) || get16(end + 8) != get16(end + 10))
        return MSIX_CORRUPT;
    uint64_t count = get16(end + 10), size = get32(end + 12), start = get32(end + 16), stop = a->size - END;
    if (count == 0xffff || size == UINT32_MAX || start == UINT32_MAX) {
        if (stop < sizeof info || !read_at(a, stop - sizeof info, info, sizeof info) ||
            get32(info) != 0x06064b50 || get64(info + 4) != END64 - 12 || get32(info + 16) || get32(info + 20) ||
            get64(info + 24) != get64(info + 32) || get32(info + END64) != 0x07064b50 ||
            get64(info + END64 + 8) != stop - sizeof info)
            return MSIX_CORRUPT;
        stop -= sizeof info;
        count = get64(info + 32);
        size = get64(info + 40);
        start = get64(info + 48);
    }
    if (!count || count > COUNT_LIMIT || size > TAIL_LIMIT || size > stop || start != stop - size)
        return MSIX_CORRUPT;
    a->count = (u32)count;
    a->directory = (u32)size;
    a->tail_size = (u32)(a->size - start);
    a->tail = malloc(a->tail_size);
    a->entries = malloc(a->count * sizeof *a->entries);
    a->names = malloc((a->directory + a->count) * 2);
    if (!a->tail || !a->entries || !a->names)
        return MSIX_NO_MEMORY;
    if (!read_at(a, start, a->tail, a->tail_size))
        return MSIX_CORRUPT;
    u16 *name = a->names;
    const u8 *p = a->tail, *limit = p + a->directory;
    for (u32 i = 0; i < a->count; ++i) {
        MsixEntry *e = &a->entries[i];
        if (limit - p < CENTRAL || get32(p) != 0x02014b50 || record_size(p) > (uint64_t)(limit - p) ||
            (get16(p + 8) & 1)) // encrypted
            return MSIX_CORRUPT;
        *e = (MsixEntry){get32(p + 42), get32(p + 20), get32(p + 24), get16(p + 10), 0, name};
        u32 n = get16(p + 28), units = decode_name(p + CENTRAL, n, name);
        if (!units || !wide(p + CENTRAL + n, get16(p + 30), e) || (e->method && e->method != 8) ||
            (!e->method && e->size != e->packed) || e->offset >= start || e->packed > start - e->offset)
            return MSIX_CORRUPT;
        name += units;
        p += record_size(p);
    }
    if (p != limit)
        return MSIX_CORRUPT;
    a->signature = msix_find(a, L"AppxSignature.p7x");
    for (u32 i = 0; a->signature && i < a->count; ++i)
        // The digests do not cover anything after the start of the signature.
        if (&a->entries[i] != a->signature && a->entries[i].offset >= a->signature->offset)
            return MSIX_CORRUPT;
    return 0;
}
u32 msix_open(const u16 *path, MsixArchive **out) {
    *out = NULL;
    MsixArchive *a = malloc(sizeof *a);
    if (!a)
        return MSIX_NO_MEMORY;
    *a = (MsixArchive){0};
    // Nobody may change the file between its verification and the extraction.
    a->file = CreateFileW(path, 0x80000000u, 1, NULL, 3, 0, 0);
    if (a->file == UINTPTR_MAX) {
        u32 error = GetLastError();
        free(a);
        return 0x80070000u | (error ? error : 2);
    }
    int64_t size = 0;
    u32 status = GetFileSizeEx(a->file, &size) && size > 0 ? 0 : MSIX_CORRUPT;
    a->size = (uint64_t)size;
    if (!status)
        status = read_directory(a);
    if (status) {
        msix_close(a);
        return status;
    }
    *out = a;
    return 0;
}
void msix_close(MsixArchive *a) {
    if (!a)
        return;
    CloseHandle(a->file);
    if (a->tail) free(a->tail);
    if (a->entries) free(a->entries);
    if (a->names) free(a->names);
    free(a);
}
MsixEntry *msix_find(MsixArchive *a, const u16 *name) {
    u32 n = package_length(name) + 1;
    for (u32 i = 0; i < a->count; ++i)
        if (package_length(a->entries[i].name) + 1 == n && package_same(a->entries[i].name, name, n))
            return &a->entries[i];
    return NULL;
}

typedef struct {
    MsixSink sink;
    void *context;
    u8 *block;
    uint64_t left;
    u32 used;
} Output;
static u32 emit(Output *o, u32 bytes) {
    o->used += bytes;
    if (bytes > o->left)
        return MSIX_CORRUPT;
    o->left -= bytes;
    if (o->used < MSIX_BLOCK && o->left)
        return 0;
    u32 n = o->used;
    o->used = 0;
    return n ? o->sink(o->context, o->block, n) : 0;
}
static void *zalloc_cb(void *state, unsigned count, unsigned size) {
    (void)state;
    return size && count <= UINT32_MAX / size ? malloc((size_t)count * size) : NULL;
}
static void zfree_cb(void *state, void *block) {
    (void)state;
    if (block)
        free(block);
}
u32 msix_extract(MsixArchive *a, const MsixEntry *e, MsixSink sink, void *context) {
    u8 head[LOCAL];
    if (!read_at(a, e->offset, head, LOCAL) || get32(head) != 0x04034b50 || get16(head + 8) != e->method)
        return MSIX_CORRUPT;
    uint64_t at = e->offset + LOCAL + get16(head + 26) + get16(head + 28), left = e->packed;
    u8 *input = malloc(INPUT + MSIX_BLOCK);
    if (!input)
        return MSIX_NO_MEMORY;
    Output o = {sink, context, input + INPUT, e->size, 0};
    z_stream z = {0};
    z.zalloc = zalloc_cb;
    z.zfree = zfree_cb;
    if (e->method && inflateInit2(&z, -15) != Z_OK) {
        free(input);
        return MSIX_NO_MEMORY;
    }
    u32 status = 0;
    int done = !e->method && !left;
    while (!done && !status) {
        u32 n = left < INPUT ? (u32)left : INPUT;
        if (!n || !read_at(a, at, input, n)) {
            status = MSIX_CORRUPT;
            break;
        }
        at += n;
        left -= n;
        if (!e->method) {
            for (u32 i = 0; i < n && !status;) {
                u32 part = MSIX_BLOCK - o.used < n - i ? MSIX_BLOCK - o.used : n - i;
                memcpy(o.block + o.used, input + i, part);
                i += part;
                status = emit(&o, part);
            }
            done = !left;
            continue;
        }
        z.next_in = input;
        z.avail_in = n;
        for (;;) {
            u32 room = MSIX_BLOCK - o.used;
            z.next_out = o.block + o.used;
            z.avail_out = room;
            int code = inflate(&z, Z_NO_FLUSH);
            if (code != Z_OK && code != Z_STREAM_END && code != Z_BUF_ERROR) {
                status = MSIX_CORRUPT;
                break;
            }
            int full = !z.avail_out;
            if ((status = emit(&o, room - z.avail_out)))
                break;
            if (code == Z_STREAM_END) {
                done = 1;
                if (z.avail_in || left)
                    status = MSIX_CORRUPT;
                break;
            }
            if (!full)
                break; // needs more input
        }
    }
    if (e->method)
        inflateEnd(&z);
    free(input);
    return status ? status : o.left ? (u32)MSIX_CORRUPT : 0;
}

typedef struct { u8 *data; u32 used; } Memory;
static u32 remember(void *context, const u8 *data, u32 bytes) {
    Memory *m = context;
    memcpy(m->data + m->used, data, bytes);
    m->used += bytes;
    return 0;
}
u32 msix_load(MsixArchive *a, const MsixEntry *e, u32 limit, u8 **data, u32 *bytes) {
    *data = NULL;
    *bytes = 0;
    if (!e)
        return MSIX_MISSING;
    if (!e->size || e->size > limit)
        return MSIX_CORRUPT;
    Memory m = {malloc((u32)e->size), 0};
    if (!m.data)
        return MSIX_NO_MEMORY;
    u32 status = msix_extract(a, e, remember, &m);
    if (status) {
        free(m.data);
        return status;
    }
    *data = m.data;
    *bytes = m.used;
    return 0;
}

u32 msix_digests(MsixArchive *a, u8 contents[32], u8 directory[32]) {
    if (!a->signature)
        return 0x800b0100u; // TRUST_E_NOSIGNATURE
    br_sha256_context hash;
    br_sha256_init(&hash);
    u8 *buffer = malloc(INPUT);
    if (!buffer)
        return MSIX_NO_MEMORY;
    uint64_t start = a->signature->offset;
    for (uint64_t at = 0; at < start;) {
        u32 n = start - at < INPUT ? (u32)(start - at) : INPUT;
        if (!read_at(a, at, buffer, n)) {
            free(buffer);
            return MSIX_CORRUPT;
        }
        br_sha256_update(&hash, buffer, n);
        at += n;
    }
    free(buffer);
    br_sha256_out(&hash, contents);

    br_sha256_init(&hash);
    const u8 *p = a->tail;
    u32 size = a->directory, skip = (u32)(a->signature - a->entries);
    for (u32 i = 0; i < a->count; ++i, p += record_size(p))
        if (i == skip)
            size -= record_size(p);
        else
            br_sha256_update(&hash, p, record_size(p));
    u8 end[END64 + LOCATOR + END];
    u32 n = a->tail_size - a->directory;
    if (n > sizeof end)
        return MSIX_CORRUPT;
    memcpy(end, p, n);
    if (n > END) {
        put64(end + 24, a->count - 1);
        put64(end + 32, a->count - 1);
        put64(end + 40, size);
        put64(end + 48, start);
        put64(end + END64 + 8, start + size);
    }
    // Saturated fields refer to the ZIP64 record and stay.
    u8 *last = end + n - END;
    for (u32 i = 8; i < 12; i += 2)
        if (get16(last + i) != 0xffff) {
            last[i] = (u8)(a->count - 1);
            last[i + 1] = (u8)((a->count - 1) >> 8);
        }
    if (get32(last + 12) != UINT32_MAX) put32(last + 12, size);
    if (get32(last + 16) != UINT32_MAX) put32(last + 16, (u32)start);
    br_sha256_update(&hash, end, n);
    br_sha256_out(&hash, directory);
    return 0;
}
