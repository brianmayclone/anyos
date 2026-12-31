// SPDX-License-Identifier: MIT
// FDI is a cdecl callback interface. Input and output streams and allocation
// belong to the client. A cabinet path is never opened directly by WXE.
#include "dispatcher.h"
#ifndef _M_IX86
typedef uint8_t u8;
#define FDI __declspec(dllexport) // cabinet.dll forwards to these
#else
#define FDI
#endif
#define Z_SOLO
#include "../../../third_party/libgit2/deps/zlib/zlib.h"
typedef struct {
    int operation, type, failed;
} Error;
typedef struct {
    int size;
    const char *name, *disk, *path;
    void *user;
    intptr_t file;
    u16 date, time, attr, set, index, folder;
    int error;
} Notification;
#ifdef _M_IX86
_Static_assert(sizeof(Notification) == 40, "FDINOTIFICATION i386");
#endif
typedef void *(*Alloc)(u32);
typedef void (*Free)(void *);
typedef intptr_t (*Open)(const char *, int, int);
typedef u32 (*Read)(intptr_t, void *, u32);
typedef u32 (*Write)(intptr_t, const void *, u32);
typedef int (*Close)(intptr_t);
typedef int (*Seek)(intptr_t, int, int);
typedef intptr_t (*Notify)(int, Notification *);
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
enum { MAX_TABLES = 32 * 1024 * 1024, BLOCK = 32768, WHOLE_FOLDER = 8 * 1024 * 1024 };
static int fail(Error *e, int code) {
    if (e)
        *e = (Error){code, 0, code != 0};
    return !code;
}
FDI Context *FDICreate(Alloc alloc, Free release, Open open, Read read, Write write, Close close, Seek seek,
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
FDI int FDIDestroy(Context *ctx) {
    if (!ctx || ctx->busy)
        return 0;
    ctx->release(ctx);
    return 1;
}
static u16 le16(const u8 *p) { return p[0] | (p[1] << 8); }
static u32 le32(const u8 *p) { return le16(p) | ((u32)le16(p + 2) << 16); }

typedef struct {
    int size;
    u16 folders, files, set, index;
    int reserve, previous, next;
} CabinetInfo;
_Static_assert(sizeof(CabinetInfo) == 24, "FDICABINETINFO");

static int read_exact(Context *ctx, intptr_t fd, u8 *buf, u32 count) {
    while (count) {
        u32 got = ctx->read(fd, buf, count);
        if (!got || got > count)
            return 0;
        count -= got;
        buf += got;
    }
    return 1;
}

// Probe CFHEADER at the caller's current position. This is metadata only:
// a spanning or large cabinet can be identified even if we cannot extract it.
static int probe_header(Context *ctx, intptr_t fd, CabinetInfo *out) {
    u8 h[36];
    if (!read_exact(ctx, fd, h, sizeof h) || le32(h) != 0x4643534d)
        return 2; // FDIERROR_NOT_A_CABINET
    if (h[25] != 1 || h[24] > 3)
        return 3; // FDIERROR_UNKNOWN_CABINET_VERSION
    u32 size = le32(h + 8), files_at = le32(h + 16), flags = le16(h + 30);
    u16 folders = le16(h + 26), files = le16(h + 28);
    if ((flags & ~7u) || size > INT32_MAX || files_at < sizeof h || files_at > size ||
        (!folders && files) || (u32)files * 17 > size - files_at)
        return 4; // FDIERROR_CORRUPT_CABINET
    u32 room = files_at - sizeof h, stride = 8;
    if (flags & 4) {
        u8 extra[4];
        if (room < sizeof extra || !read_exact(ctx, fd, extra, sizeof extra))
            return 4;
        u32 skip = le16(extra);
        if (skip > room - sizeof extra || (skip && ctx->seek(fd, skip, 1) < 0))
            return 4;
        room -= sizeof extra + skip;
        stride += extra[2];
    }
    if (stride * folders > room)
        return 4;
    room -= stride * folders;
    // Each linked volume has two NUL-terminated fields, cabinet and disk.
    // Consume neither folder records nor any bytes past the name limit.
    for (unsigned n = 2 * ((flags & 1) + ((flags >> 1) & 1)); n; --n) {
        u8 ch;
        unsigned left = 256;
        do {
            if (!left || !room || !read_exact(ctx, fd, &ch, 1))
                return 4;
            --room;
            --left;
        } while (ch);
    }
    *out = (CabinetInfo){(int)size, folders, files, le16(h + 32), le16(h + 34),
                         !!(flags & 4), !!(flags & 1), !!(flags & 2)};
    return 0;
}

FDI int FDIIsCabinet(Context *ctx, intptr_t fd, CabinetInfo *out) {
    if (!ctx || ctx->busy)
        return 0;
    if (!out) {
        SetLastError(160); // ERROR_BAD_ARGUMENTS
        return 0;
    }
    if (fd == -1) {
        SetLastError(6);
        return 0;
    }
    // A caller-defined handle of zero is valid. The caller retains ownership.
    ctx->busy = 1;
    int error = probe_header(ctx, fd, out);
    ctx->busy = 0;
    // A format probe leaves the extraction error record alone. Installers
    // routinely probe ordinary MSI files before deciding how to open them.
    return error == 0;
}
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
    u32 size, tables, files, folder_count, folder_step, reserved;
} Cabinet;

#include "cabinet_lzx.h"

// Decodes one folder block by block. Only the history that later blocks can
// refer to stays in memory, so archives may be larger than free memory.
typedef struct {
    Context *ctx;
    const Cabinet *cab;
    intptr_t fd;
    Lzx *lzx;
    u8 *buffer, *input, *plain, *whole;
    u32 capacity, history, used; // used counts the bytes in buffer.
    u32 at, blocks, method;
    const u8 *block; // Current block, its place in the folder and its size.
    u32 pos, count;
} Folder;

static void folder_close(Folder *f) {
    if (f->lzx)
        f->ctx->release(f->lzx);
    if (f->buffer)
        f->ctx->release(f->buffer);
    if (f->input)
        f->ctx->release(f->input);
    if (f->plain)
        f->ctx->release(f->plain);
    if (f->whole)
        f->ctx->release(f->whole);
    *f = (Folder){0};
}

static int folder_open(Folder *f, Context *ctx, const Cabinet *cab, intptr_t fd, u32 index) {
    const u8 *record = cab->folders + index * cab->folder_step;
    folder_close(f);
    f->ctx = ctx;
    f->cab = cab;
    f->fd = fd;
    f->at = le32(record);
    f->blocks = le16(record + 4);
    f->method = le16(record + 6);
    if (!f->blocks || f->at > cab->size)
        return 4;
    if (f->method == 1) {
        f->history = BLOCK;
    } else if (f->method) {
        unsigned bits = f->method >> 8;
        if ((f->method & 255) != 3 || bits < 15 || bits > 21)
            return 6;
        f->history = 1u << bits;
        f->lzx = ctx->alloc(sizeof *f->lzx);
        f->plain = ctx->alloc(BLOCK);
        if (!f->lzx || !f->plain)
            return 5;
        lzx_init(f->lzx, bits);
    }
    // Room for several blocks keeps the history from being moved each time.
    f->capacity = f->history + (f->history ? 8 : 1) * BLOCK;
    f->buffer = ctx->alloc(f->capacity);
    f->input = ctx->alloc(8 + 255 + 65535);
    if (!f->buffer || !f->input)
        return 5;
    return ctx->seek(fd, (int)f->at, 0) < 0 ? 4 : 0;
}

static int folder_next(Folder *f) {
    u32 head = 8 + f->cab->reserved;
    if (!f->blocks || f->at > f->cab->size || f->cab->size - f->at < head ||
        !read_exact(f->ctx, f->fd, f->input, head))
        return 4;
    u32 sum = le32(f->input), packed = le16(f->input + 4), n = le16(f->input + 6);
    f->at += head;
    if (!n || n > BLOCK || packed > f->cab->size - f->at || !read_exact(f->ctx, f->fd, f->input + head, packed))
        return 4;
    if (sum && sum != checksum(f->input + 4, head - 4 + packed))
        return 4;
    f->at += packed;
    --f->blocks;
    f->pos += f->count;
    f->count = n;
    const u8 *src = f->input + head;
    if (!f->method) {
        f->block = src;
        return packed == n ? 0 : 4;
    }
    if (f->capacity - f->used < BLOCK) {
        u32 drop = f->used - f->history;
        for (u32 i = 0; i < f->history; ++i)
            f->buffer[i] = f->buffer[drop + i];
        f->used = f->history;
    }
    if (f->lzx) {
        if ((f->blocks && n != BLOCK) || !lzx_frame(f->lzx, src, packed, f->buffer, f->used, n) ||
            (!f->blocks && f->lzx->remaining))
            return 4;
    } else if (!mszip(f->ctx, src, packed, f->buffer, f->used, n)) {
        return 4;
    }
    f->block = f->buffer + f->used;
    f->used += n;
    if (f->lzx && f->lzx->intel) {
        // Later matches refer to the untranslated bytes.
        for (u32 i = 0; i < n; ++i)
            f->plain[i] = f->block[i];
        lzx_translate_frame(f->plain, n, f->pos, f->lzx->intel);
        f->block = f->plain;
    }
    return 0;
}

// Decode a small folder completely before the client hears of its files, so
// that a damaged one delivers nothing. Larger folders are read as a stream.
static int folder_preload(Folder *f) {
    u8 *whole = f->ctx->alloc(f->blocks * BLOCK);
    if (!whole)
        return 5;
    f->whole = whole;
    u32 size = 0;
    while (f->blocks) {
        int error = folder_next(f);
        if (error)
            return error;
        for (u32 i = 0; i < f->count; ++i)
            whole[size + i] = f->block[i];
        size += f->count;
    }
    f->block = whole;
    f->pos = 0;
    f->count = size;
    return 0;
}

// Write size bytes of the open folder, starting at offset.
static int folder_copy(Folder *f, u32 offset, u32 size, intptr_t target) {
    while (size) {
        while (offset - f->pos >= f->count) {
            int error = folder_next(f);
            if (error)
                return error;
        }
        u32 skip = offset - f->pos, take = f->count - skip;
        if (take > size)
            take = size;
        if (f->ctx->write(target, f->block + skip, take) != take)
            return 8;
        offset += take;
        size -= take;
    }
    return 0;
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

// data holds the headers and both tables. File contents are read from fd.
static int extract(Context *ctx, intptr_t fd, const Cabinet *cab, Notify notify, void *user) {
    const u8 *data = cab->data;
    u32 count = le16(data + 28), n = cab->folder_count;
    Notification note = {0};
    note.user = user;
    note.set = le16(data + 32);
    note.index = le16(data + 34);
    note.name = note.disk = note.path = "";
    if (notify(0, &note) == -1)
        return 11;
    u32 at = cab->files, current = UINT32_MAX, last = 0;
    Folder folder = {0};
    int error = 0;
    for (u32 i = 0; i < count; i++) {
        if (cab->tables - at < 17) {
            error = 4;
            break;
        }
        const u8 *f = data + at;
        u32 size = le32(f), offset = le32(f + 4);
        u16 index = le16(f + 8);
        at += 16;
        const char *name = (const char *)(data + at);
        while (at < cab->tables && data[at])
            at++;
        if (at == cab->tables || index >= n || index < last || !safe_name(name)) {
            error = 4;
            break;
        }
        at++;
        last = index;
        u32 available = le16(cab->folders + index * cab->folder_step + 4) * BLOCK;
        if (offset > available || size > available - offset || size > INT32_MAX) {
            error = 4;
            break;
        }
        if (current != index && available <= WHOLE_FOLDER) {
            error = folder_open(&folder, ctx, cab, fd, index);
            if (!error)
                error = folder_preload(&folder);
            if (error)
                break;
            current = index;
        }
        note.name = name;
        note.user = user;
        note.size = (int)size;
        note.folder = index;
        note.date = le16(f + 10);
        note.time = le16(f + 12);
        note.attr = le16(f + 14);
        note.file = 0;
        intptr_t target = notify(2, &note); // fdintCOPY_FILE
        if (target == -1) {
            error = 11;
            break;
        }
        if (!target)
            continue;
        // Files usually follow each other. Start over for one that lies before
        // the current block.
        if (current != index || offset < folder.pos) {
            error = folder_open(&folder, ctx, cab, fd, index);
            current = index;
        }
        if (!error)
            error = folder_copy(&folder, offset, size, target);
        if (error) {
            ctx->close(target);
            break;
        }
        note.file = target;
        intptr_t closed = notify(3, &note); // fdintCLOSE_FILE_INFO owns the close
        if (closed <= 0) {
            error = closed == -1 ? 11 : 8;
            break;
        }
    }
    folder_close(&folder);
    return error;
}

static int read_tables(Context *ctx, intptr_t fd, u8 *head, Cabinet *cab, u8 **memory) {
    if (!read_exact(ctx, fd, head, 36) || le32(head) != 0x4643534d)
        return 2;
    if (head[24] != 3 || head[25] != 1)
        return 3;
    u32 flags = le16(head + 30), size = le32(head + 8), files = le32(head + 16), n = le16(head + 26);
    if (flags & ~4u)
        return 6; // multi-volume
    // A cabinet without files needs no folder. Setup programs carry such ones.
    if (size < 36 || size > INT32_MAX || (!n && le16(head + 28)) || files < 36 || files > size || files > MAX_TABLES)
        return 4;
    // The folder records come first and tell where the contents begin.
    u8 *data = ctx->alloc(files);
    if (!data)
        return 5;
    *memory = data;
    for (u32 i = 0; i < 36; i++)
        data[i] = head[i];
    if (!read_exact(ctx, fd, data + 36, files - 36))
        return 4;
    u32 at = 36, step = 8, reserved = 0;
    if (flags & 4) {
        if (files < 40)
            return 4;
        at = 40 + le16(data + 36);
        step += data[38];
        reserved = data[39];
    }
    if (at + n * step > files)
        return 4;
    u32 end = size;
    for (u32 i = 0; i < n; i++) {
        u32 start = le32(data + at + i * step);
        if (start >= files && start < end)
            end = start;
    }
    if (end > MAX_TABLES)
        end = MAX_TABLES;
    u8 *all = ctx->alloc(end);
    if (!all)
        return 5;
    for (u32 i = 0; i < files; i++)
        all[i] = data[i];
    ctx->release(data);
    *memory = all;
    if (!read_exact(ctx, fd, all + files, end - files))
        return 4;
    *cab = (Cabinet){all, all + at, size, end, files, n, step, reserved};
    return 0;
}

static int read_cabinet(Context *ctx, intptr_t fd, Notify notify, void *user) {
    u8 head[36], *memory = NULL;
    Cabinet cab;
    int error = read_tables(ctx, fd, head, &cab, &memory);
    if (!error)
        error = extract(ctx, fd, &cab, notify, user);
    if (memory)
        ctx->release(memory);
    return error;
}

FDI int FDICopy(Context *ctx, const char *name, const char *directory, int flags, Notify notify, void *decrypt,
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
    intptr_t fd = ctx->open(path, 0x8000, 0);
    int error = 1;
    if (fd != -1) {
        error = read_cabinet(ctx, fd, notify, user);
        ctx->close(fd);
    }
    ctx->busy = 0;
    return fail(ctx->error, error);
}

// SetupAPI's Unicode callback ABI is different from the FDI callback ABI.
// The caller chooses every destination. A name from the archive is never
// treated as a path to open on its own.
typedef u32 (__stdcall *SetupCallback)(void *, u32, uintptr_t, uintptr_t);
typedef struct {
    const u16 *directory, *filename, *disk;
    u16 set, index;
} SetupCabinet;
typedef struct {
    const u16 *name;
    u32 size, error;
    u16 date, time, attributes, target[260];
} SetupMember;
typedef struct {
    const u16 *target, *source;
    u32 error, flags;
} SetupPaths;
_Static_assert(offsetof(SetupMember, target) == sizeof(void *) + 14, "FILE_IN_CABINET_INFOW");
typedef struct {
    SetupCallback callback;
    void *user;
    u32 error;
    u16 source[260], directory[260], name[260], target[260], temporary[260];
    u16 *filename;
} SetupState;

extern void *malloc(size_t);
extern void free(void *);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall WriteFile(uintptr_t, const void *, u32, u32 *, void *);
DISPATCH_IMPORT u32 __stdcall SetFilePointer(uintptr_t, int, int *, u32);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT int __stdcall DeleteFileW(const u16 *);
DISPATCH_IMPORT int __stdcall MoveFileExW(const u16 *, const u16 *, u32);
DISPATCH_IMPORT u32 __stdcall GetTempFileNameW(const u16 *, const u16 *, u32, u16 *);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);

static void *setup_alloc(u32 bytes) { return malloc(bytes); }
static u32 setup_read(intptr_t fd, void *data, u32 n) {
    u32 got;
    return ReadFile(fd, data, n, &got, NULL) ? got : UINT32_MAX;
}
static u32 setup_write(intptr_t fd, const void *data, u32 n) {
    u32 sent = 0;
    while (sent < n) {
        u32 written;
        if (!WriteFile(fd, (const u8 *)data + sent, n - sent, &written, NULL) ||
            !written || written > n - sent)
            return UINT32_MAX;
        sent += written;
    }
    return sent;
}
static int setup_seek(intptr_t fd, int offset, int origin) {
    return (int)SetFilePointer(fd, offset, NULL, origin);
}
static int setup_close(intptr_t fd) { return CloseHandle(fd) ? 0 : -1; }

static int setup_failed(SetupState *s, u32 error) {
    s->error = error ? error : 31;
    return -1;
}

static intptr_t setup_target(SetupState *s, Notification *n) {
    if (!MultiByteToWideChar(n->attr & 0x80 ? 65001 : 0, 0, n->name, -1, s->name, 260))
        return setup_failed(s, 1113);
    SetupMember member = {s->name, (u32)n->size, 0, n->date, n->time, n->attr, {0}};
    u32 action = s->callback(s->user, 0x11, (uintptr_t)&member, (uintptr_t)s->source);
    if (action == 2) // FILEOP_SKIP
        return 0;
    if (action != 1)
        return setup_failed(s, action ? 87 : 995);
    unsigned len = 0;
    while (len < 260 && member.target[len])
        ++len;
    if (!len || len == 260)
        return setup_failed(s, len ? 206 : 123);
    u16 *part = NULL;
    u32 size = GetFullPathNameW(member.target, 260, s->target, &part);
    if (!size || size >= 260 || !part || !*part)
        return setup_failed(s, size >= 260 ? 206 : 123);
    // Write beside the destination. On bad input or partial writes, never
    // replace a previously existing file with the failed extraction.
    u16 saved = *part;
    *part = 0;
    const u16 *prefix = (saved == 'C' || saved == 'c') ? L"TMP" : L"CAB";
    u32 ok = GetTempFileNameW(s->target, prefix, 0, s->temporary);
    *part = saved;
    if (!ok)
        return setup_failed(s, GetLastError());
    uintptr_t fd = CreateFileW(s->temporary, 0x40000000, 0, NULL, 3, 0, 0);
    if (fd == UINTPTR_MAX)
        return setup_failed(s, GetLastError());
    if (!fd) {
        CloseHandle(fd);
        return setup_failed(s, 6);
    }
    return fd;
}

static intptr_t setup_notify(int event, Notification *n) {
    SetupState *s = n->user;
    if (event == 0) {
        SetupCabinet info = {s->directory, s->filename, L"", n->set, n->index};
        u32 error = s->callback(s->user, 0x10, (uintptr_t)&info, 0);
        return error ? setup_failed(s, error) : 0;
    }
    if (event == 2)
        return setup_target(s, n);
    if (event != 3)
        return setup_failed(s, 50);
    u32 error = 0;
    if (!CloseHandle(n->file) || !MoveFileExW(s->temporary, s->target, 1))
        error = GetLastError() ? GetLastError() : 29;
    else
        s->temporary[0] = 0;
    SetupPaths paths = {s->target, s->source, error, 0};
    u32 result = s->callback(s->user, 0x13, (uintptr_t)&paths, 0);
    return error || result ? setup_failed(s, error ? error : result) : 1;
}

static u32 iterate_cabinet(SetupState *s, const u16 *path) {
    u32 len = GetFullPathNameW(path, 260, s->source, &s->filename);
    if (!len || len >= 260 || !s->filename || !*s->filename)
        return len >= 260 ? 206 : 123;
    unsigned split = s->filename - s->source;
    for (unsigned i = 0; i < split; ++i)
        s->directory[i] = s->source[i];
    s->directory[split] = 0;
    uintptr_t input = CreateFileW(s->source, 0x80000000, 1, NULL, 3, 0, 0);
    if (input == UINTPTR_MAX)
        return GetLastError() ? GetLastError() : 2;
    Context ctx = {.alloc = setup_alloc, .release = free, .read = setup_read,
                   .write = setup_write, .close = setup_close, .seek = setup_seek};
    int error = read_cabinet(&ctx, input, setup_notify, s);
    CloseHandle(input);
    if (s->temporary[0])
        DeleteFileW(s->temporary);
    if (s->error)
        return s->error;
    switch (error) {
    case 0: return 0;
    case 5: return 8;
    case 6: return 50;
    case 8: return 29;
    default: return 13;
    }
}

int WIN(SetupIterateCabinetW, 16)
    SetupIterateCabinetW(const u16 *path, u32 reserved, SetupCallback callback, void *user) {
    if (!path || !*path || reserved || !callback) {
        SetLastError(87);
        return 0;
    }
    SetupState *s = malloc(sizeof *s);
    if (!s) {
        SetLastError(8);
        return 0;
    }
    s->callback = callback;
    s->user = user;
    s->temporary[0] = 0;
    s->error = 0;
    u32 error = iterate_cabinet(s, path);
    free(s);
    if (error)
        SetLastError(error);
    return !error;
}
