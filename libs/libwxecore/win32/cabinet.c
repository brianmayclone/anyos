// SPDX-License-Identifier: MIT
// FDI is a cdecl callback interface. Input and output streams and allocation
// belong to the client. A cabinet path is never opened directly by WXE.
#include "runtime.h"
#define Z_SOLO
#include "../../../third_party/libgit2/deps/zlib/zlib.h"
typedef struct {
    int operation, type, failed;
} Error;
typedef struct {
    int size;
    const char *name, *disk, *path;
    void *user;
    int file;
    u16 date, time, attr, set, index, folder;
    int error;
} Notification;
_Static_assert(sizeof(Notification) == 40, "FDINOTIFICATION i386");
typedef void *(*Alloc)(u32);
typedef void (*Free)(void *);
typedef int (*Open)(const char *, int, int);
typedef u32 (*Read)(int, void *, u32);
typedef u32 (*Write)(int, const void *, u32);
typedef int (*Close)(int);
typedef int (*Seek)(int, int, int);
typedef int (*Notify)(int, Notification *);
typedef struct {
    Alloc alloc;
    Free release;
    Open open;
    Read read;
    Write write;
    Close close;
    Seek seek;
    Error *error;
    int busy;
} Context;
enum { MAX_ARCHIVE = 128 * 1024 * 1024, MAX_FILES = 16384, BLOCK = 32768 };
static int fail(Error *e, int code) {
    if (e)
        *e = (Error){code, 0, code != 0};
    return !code;
}
Context *FDICreate(Alloc alloc, Free release, Open open, Read read, Write write, Close close, Seek seek,
                   int cpu, Error *error) {
    (void)cpu;
    if (!alloc || !release || !open || !read || !write || !close || !seek) {
        fail(error, 7);
        return NULL;
    }
    Context *ctx = alloc(sizeof *ctx);
    if (!ctx) {
        fail(error, 5);
        return NULL;
    }
    *ctx = (Context){alloc, release, open, read, write, close, seek, error, 0};
    fail(error, 0);
    return ctx;
}
int FDIDestroy(Context *ctx) {
    if (!ctx || ctx->busy)
        return 0;
    ctx->release(ctx);
    return 1;
}
static u16 le16(const u8 *p) { return p[0] | (p[1] << 8); }
static u32 le32(const u8 *p) { return le16(p) | ((u32)le16(p + 2) << 16); }
static void *zalloc_cb(void *state, unsigned count, unsigned size) {
    if (!size || count > UINT32_MAX / size)
        return NULL;
    return ((Context *)state)->alloc(count * size);
}
static void zfree_cb(void *state, void *block) {
    if (block)
        ((Context *)state)->release(block);
}
// CFDATA XOR checksum. Tail bytes, unlike complete words, are most
// significant first. The checksum includes the sizes and reserved data.
static u32 checksum(const u8 *p, u32 n) {
    u32 value = 0, tail = 0;
    while (n >= 4) {
        value ^= le32(p);
        p += 4;
        n -= 4;
    }
    while (n--)
        tail = (tail << 8) | *p++;
    return value ^ tail;
}
static int mszip(Context *ctx, const u8 *src, u32 packed, u8 *out, u32 used, u32 count) {
    if (packed < 3 || src[0] != 'C' || src[1] != 'K')
        return 0;
    z_stream z = {0};
    z.zalloc = zalloc_cb;
    z.zfree = zfree_cb;
    z.opaque = ctx;
    if (inflateInit2(&z, -15) != Z_OK)
        return 0;
    u32 history = used < BLOCK ? used : BLOCK;
    int ok = !history || inflateSetDictionary(&z, out + used - history, history) == Z_OK;
    z.next_in = (u8 *)src + 2;
    z.avail_in = packed - 2;
    z.next_out = out + used;
    z.avail_out = count;
    ok = ok && inflate(&z, Z_FINISH) == Z_STREAM_END && z.total_out == count;
    inflateEnd(&z);
    return ok;
}

typedef struct {
    const u8 *data, *folders;
    u32 size, files, folder_count, folder_step, reserved;
} Cabinet;

#include "cabinet_lzx.h"

static int decode_folder(Context *ctx, const Cabinet *cab, const u8 *f, Lzx *lzx,
                         u8 **result, u32 *size) {
    u32 at = le32(f), blocks = le16(f + 4), method = le16(f + 6);
    if (!blocks || blocks > MAX_ARCHIVE / BLOCK)
        return 4;
    u8 *dst = ctx->alloc(blocks * BLOCK);
    if (!dst)
        return 5;
    *result = dst;
    u32 used = 0;
    for (u32 i = 0; i < blocks; i++) {
        if (at > cab->size || cab->size - at < 8 + cab->reserved)
            return 4;
        const u8 *block = cab->data + at;
        u32 packed = le16(block + 4), n = le16(block + 6), sum = le32(block);
        at += 8 + cab->reserved;
        if (!n || n > BLOCK || packed > cab->size - at)
            return 4;
        if (sum && sum != checksum(block + 4, 4 + cab->reserved + packed))
            return 4;
        const u8 *src = cab->data + at;
        if (lzx) {
            if ((i + 1 < blocks && n != BLOCK) || !lzx_frame(lzx, src, packed, dst, used, n))
                return 4;
        } else if (method == 1) {
            if (!mszip(ctx, src, packed, dst, used, n))
                return 4;
        } else {
            if (packed != n)
                return 4;
            for (u32 j = 0; j < n; j++)
                dst[used + j] = src[j];
        }
        used += n;
        at += packed;
    }
    if (lzx) {
        if (lzx->remaining)
            return 4;
        lzx_translate(dst, used, lzx->intel);
    }
    *size = used;
    return 0;
}

static int folder(Context *ctx, const Cabinet *cab, u16 index, u8 **result, u32 *size) {
    const u8 *f = cab->folders + index * cab->folder_step;
    u32 method = le16(f + 6);
    if (method <= 1)
        return decode_folder(ctx, cab, f, NULL, result, size);
    unsigned bits = method >> 8;
    if ((method & 255) != 3 || bits < 15 || bits > 21)
        return 6;
    Lzx *state = ctx->alloc(sizeof *state);
    if (!state)
        return 5;
    lzx_init(state, bits);
    int status = decode_folder(ctx, cab, f, state, result, size);
    ctx->release(state);
    return status;
}

static int safe_name(const char *p) {
    if (!*p)
        return 0;
    for (;;) {
        const char *part = p;
        while (*p && *p != '/' && *p != 92) {
            if (*p == ':' || (u8)*p < 32)
                return 0;
            p++;
        }
        if (part == p || p[-1] == '.' || p[-1] == ' ')
            return 0;
        if (!*p)
            return 1;
        p++;
    }
}

static int extract(Context *ctx, const u8 *data, u32 len, Notify notify, void *user) {
    if (len < 36 || le32(data) != 0x4643534d)
        return 2;
    if (data[24] != 3 || data[25] != 1)
        return 3;
    u32 count = le16(data + 28), flags = le16(data + 30), n = le16(data + 26);
    if (flags & ~4u)
        return 6; // multi-volume
    Cabinet cab = {data, NULL, le32(data + 8), le32(data + 16), n, 8, 0};
    if (cab.size > len || !n || count > MAX_FILES || cab.files > cab.size)
        return 4;
    u32 at = 36;
    if (flags & 4) {
        if (cab.size < 40)
            return 4;
        at = 40 + le16(data + 36);
        cab.folder_step += data[38];
        cab.reserved = data[39];
    }
    if (at + n * cab.folder_step > cab.files)
        return 4;
    cab.folders = data + at;
    Notification note = {0};
    note.user = user;
    note.set = le16(data + 32);
    note.index = le16(data + 34);
    note.name = note.disk = note.path = "";
    if (notify(0, &note) == -1)
        return 11;
    at = cab.files;
    u32 current = UINT32_MAX, available = 0;
    u8 *output = NULL;
    int error = 0;
    for (u32 i = 0; i < count; i++) {
        if (cab.size - at < 17) {
            error = 4;
            break;
        }
        const u8 *f = data + at;
        u32 size = le32(f), offset = le32(f + 4);
        u16 index = le16(f + 8);
        at += 16;
        const char *name = (const char *)(data + at);
        while (at < cab.size && data[at])
            at++;
        if (at == cab.size || index >= n || (current != UINT32_MAX && index < current) || !safe_name(name)) {
            error = 4;
            break;
        }
        at++;
        if (current != index) {
            if (output)
                ctx->release(output);
            output = NULL;
            error = folder(ctx, &cab, index, &output, &available);
            if (error)
                break;
            current = index;
        }
        if (offset > available || size > available - offset) {
            error = 4;
            break;
        }
        note.name = name;
        note.user = user;
        note.size = (int)size;
        note.folder = index;
        note.date = le16(f + 10);
        note.time = le16(f + 12);
        note.attr = le16(f + 14);
        note.file = 0;
        int target = notify(2, &note); // fdintCOPY_FILE
        if (target == -1) {
            error = 11;
            break;
        }
        if (!target)
            continue;
        for (u32 sent = 0; sent < size;) {
            u32 take = size - sent;
            if (take > BLOCK)
                take = BLOCK;
            if (ctx->write(target, output + offset + sent, take) != take) {
                ctx->close(target);
                error = 8;
                break;
            }
            sent += take;
        }
        if (error)
            break;
        note.file = target;
        int closed = notify(3, &note); // fdintCLOSE_FILE_INFO owns the close
        if (closed <= 0) {
            error = closed == -1 ? 11 : 8;
            break;
        }
    }
    if (output)
        ctx->release(output);
    return error;
}

int FDICopy(Context *ctx, const char *name, const char *directory, int flags, Notify notify, void *decrypt,
            void *user) {
    if (!ctx || ctx->busy)
        return 0;
    if (!name || !directory || !notify || flags || decrypt)
        return fail(ctx->error, 7);
    char path[1024];
    u32 n = 0;
    for (const char *p = directory; *p; p++) {
        if (n == sizeof(path) - 1)
            return fail(ctx->error, 1);
        path[n++] = *p;
    }
    for (const char *p = name; *p; p++) {
        if (n == sizeof(path) - 1)
            return fail(ctx->error, 1);
        path[n++] = *p;
    }
    path[n] = 0;
    ctx->busy = 1;
    int fd = ctx->open(path, 0x8000, 0), error = 1;
    if (fd != -1) {
        u8 header[36];
        error = 2;
        if (ctx->read(fd, header, sizeof header) == sizeof header && le32(header) == 0x4643534d) {
            u32 length = le32(header + 8);
            error = 4;
            if (length >= 36 && length <= MAX_ARCHIVE) {
                u8 *data = ctx->alloc(length);
                if (!data)
                    error = 5;
                else {
                    for (unsigned i = 0; i < 36; i++)
                        data[i] = header[i];
                    u32 done = 36;
                    while (done < length) {
                        u32 want = length - done;
                        if (want > BLOCK)
                            want = BLOCK;
                        u32 got = ctx->read(fd, data + done, want);
                        if (!got || got > want)
                            break;
                        done += got;
                    }
                    if (done == length)
                        error = extract(ctx, data, length, notify, user);
                    ctx->release(data);
                }
            }
        }
        ctx->close(fd);
    }
    ctx->busy = 0;
    return fail(ctx->error, error);
}
