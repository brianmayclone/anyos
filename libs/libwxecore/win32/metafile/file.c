// SPDX-License-Identifier: MIT
// PE32+: enhanced metafiles as objects. A device context writes one, then it
// stands alone as a block of memory with its header in front.
#include "metafile.h"

void *memcpy(void *, const void *, size_t);
void *memset(void *, int, size_t);
DISPATCH_IMPORT Handle CreateFileW(const u16 *, u32, u32, void *, u32, u32, Handle);
DISPATCH_IMPORT int ReadFile(Handle, void *, u32, u32 *, void *);
DISPATCH_IMPORT int WriteFile(Handle, const void *, u32, u32 *, void *);
DISPATCH_IMPORT int CloseHandle(Handle);
DISPATCH_IMPORT int GetFileSizeEx(Handle, long long *);
int DeleteFileW(const u16 *);

enum { FILES = 1024, MOST = 512 << 20, BASE = 0x22000000 };
static struct { u8 *volatile data; u16 turn; } files[FILES];

static u32 slot_of(Handle file) {
    u32 i = (u32)file & (FILES - 1);
    return file >> 24 == BASE >> 24 && files[i].data && ((u32)file >> 10 & 0x3fff) == (files[i].turn & 0x3fff) ? i : FILES;
}
const Header *meta_find(Handle file) {
    u32 i = slot_of(file);
    return i < FILES ? (const Header *)files[i].data : 0;
}
int wxe_meta_is_file(Handle file) { return slot_of(file) < FILES; }
Handle meta_keep(u8 *data) {
    for (u32 i = 0; i < FILES; ++i) {
        u8 *empty = 0;
        if (!__atomic_compare_exchange_n(&files[i].data, &empty, data, 0, __ATOMIC_ACQ_REL, __ATOMIC_RELAXED)) continue;
        return BASE | (files[i].turn & 0x3fffu) << 10 | i;
    }
    free(data);
    fail_with(8);
    return 0;
}
EXPORT int DeleteEnhMetaFile(Handle file) {
    u32 i = slot_of(file);
    if (i >= FILES) return fail_with(6);
    ++files[i].turn;
    free(__atomic_exchange_n(&files[i].data, 0, __ATOMIC_ACQ_REL));
    return 1;
}

void *meta_add(Recorder *m, u32 type, u32 bytes) {
    u32 size = 8 + ((bytes + 3) & ~3u);
    if (m->failed) return 0;
    if (bytes > MOST || size > MOST - m->used) goto full;
    if (m->room - m->used < size) {
        u32 room = m->used + size > MOST / 2 ? MOST : 2 * (m->used + size) + 4096;
        u8 *data = malloc(room);
        if (!data) goto full;
        memcpy(data, m->data, m->used);
        free(m->data);
        m->data = data;
        m->room = room;
    }
    Record *r = (Record *)(m->data + m->used);
    memset(r, 0, size);
    r->type = type;
    r->bytes = size;
    m->used += size;
    ++m->records;
    return r->data;
full: // The file would be incomplete, so closing it fails.
    m->failed = 1;
    fail_with(8);
    return 0;
}

static Handle create(Handle reference, const u16 *name, const Rect *frame, const u16 *title, u32 units) {
    Recorder *m = malloc(sizeof *m);
    u32 letters = 0;
    if (!m) return fail_with(8), 0;
    memset(m, 0, sizeof *m);
    Handle screen = reference ? 0 : CreateCompatibleDC(0), dc = reference ? reference : screen;
    m->device = (Size){GetDeviceCaps(dc, 8), GetDeviceCaps(dc, 10)};
    m->millimeters = (Size){GetDeviceCaps(dc, 4), GetDeviceCaps(dc, 6)};
    if (screen) DeleteDC(screen);
    if (m->device.width <= 0 || m->device.height <= 0 || m->millimeters.width <= 0 || m->millimeters.height <= 0) {
        free(m);
        return fail_with(6), 0;
    }
    if (frame) m->frame = *frame, m->framed = 1;
    if (name && *name) {
        while (name[letters]) ++letters;
        if ((m->file = malloc(2 * (size_t)letters + 2))) memcpy(m->file, name, 2 * (size_t)letters + 2);
        else m->failed = 1;
    }
    // The title follows the fixed part of the header.
    u8 *data = meta_add(m, EMR_HEADER, sizeof(Header) - 8 + 2 * units);
    Header *h = (Header *)m->data;
    if (data && units) {
        memcpy(m->data + sizeof(Header), title, 2 * units);
        h->title = units;
        h->title_at = sizeof(Header);
    }
    Handle own = m->failed ? 0 : wxe_dc_record(reference, m);
    if (own) return own;
    wxe_meta_drop(m);
    return fail_with(8), 0;
}
// The description is a name and a title, each with an end, and one more end.
EXPORT Handle CreateEnhMetaFileW(Handle reference, const u16 *name, const Rect *frame, const u16 *title) {
    u32 units = 0;
    if (title) {
        while (units < 65536 && (title[units] || title[units + 1])) ++units;
        units += 2;
    }
    return create(reference, name, frame, title, units);
}
EXPORT Handle CreateEnhMetaFileA(Handle reference, const char *name, const Rect *frame, const char *title) {
    u16 path[260], text[512];
    int units = 0;
    if (name && !MultiByteToWideChar(0, 0, name, -1, path, 260)) return 0;
    if (title) {
        int n = 0;
        while (title[n] || title[n + 1]) ++n;
        units = MultiByteToWideChar(0, 0, title, n + 2, text, 512);
        if (!units) return 0;
    }
    return create(reference, name ? path : 0, frame, text, (u32)units);
}
void meta_unlist(Recorder *m);
void wxe_meta_drop(Recorder *m) {
    meta_unlist(m);
    if (m->data) free(m->data);
    if (m->objects) free(m->objects);
    if (m->file) free(m->file);
    free(m);
}
void wxe_meta_size(const Recorder *m, int size[2]) {
    int w = m->device.width, h = m->device.height;
    // A page may be larger than the device whose units it uses.
    if (m->framed) {
        long long right = (long long)m->frame.right * w / (m->millimeters.width * 100), bottom = (long long)m->frame.bottom * h / (m->millimeters.height * 100);
        if (right > w) w = right < 0x3ffffff ? (int)right : 0x3ffffff;
        if (bottom > h) h = bottom < 0x3ffffff ? (int)bottom : 0x3ffffff;
    }
    size[0] = w, size[1] = h;
}
static int scaled(int pixels, int millimeters, int device) { return (int)((long long)pixels * millimeters * 100 / device); }

static int store(const u16 *name, const void *data, u32 bytes) {
    u32 wrote = 0;
    Handle file = CreateFileW(name, 0x40000000, 0, 0, 2, 0x80, 0);
    if (file == (Handle)-1) return 0;
    int ok = WriteFile(file, data, bytes, &wrote, 0) && wrote == bytes;
    if (!CloseHandle(file)) ok = 0;
    if (!ok) DeleteFileW(name);
    return ok;
}
EXPORT Handle CloseEnhMetaFile(Handle dc) {
    Recorder *m = wxe_dc_recorder(dc);
    if (!m) return fail_with(6), 0;
    u32 *end = meta_add(m, EMR_EOF, 12);
    if (end) end[1] = 16, end[2] = 20;
    Handle file = 0;
    if (!m->failed) {
        Header *h = (Header *)m->data;
        h->bounds = m->drawn ? (Rect){m->bounds.left, m->bounds.top, m->bounds.right - 1, m->bounds.bottom - 1} : (Rect){0, 0, -1, -1};
        h->frame = m->framed ? m->frame
                             : (Rect){scaled(h->bounds.left, m->millimeters.width, m->device.width), scaled(h->bounds.top, m->millimeters.height, m->device.height),
                                      scaled(h->bounds.right, m->millimeters.width, m->device.width), scaled(h->bounds.bottom, m->millimeters.height, m->device.height)};
        h->signature = EMF_SIGNATURE;
        h->version = 0x10000;
        h->total = m->used;
        h->records = m->records;
        h->handles = (u16)(m->object_count ? m->object_count : 1);
        h->device = m->device;
        h->millimeters = m->millimeters;
        h->micrometers = (Size){m->millimeters.width * 1000, m->millimeters.height * 1000};
        if (!m->file || store(m->file, m->data, m->used)) {
            file = meta_keep(m->data);
            m->data = 0;
        }
    }
    DeleteDC(dc); // frees the recorder as well
    return file;
}

// A header, whole records up to the end of the file, and that last record
static int valid(const u8 *data, u32 bytes) {
    const Header *h = (const Header *)data;
    if (bytes < 88 || h->type != EMR_HEADER || h->signature != EMF_SIGNATURE || h->total > bytes || h->bytes < 88) return 0;
    for (u32 at = 0; at <= h->total - 8;) {
        const Record *r = (const Record *)(data + at);
        if (r->bytes < 8 || r->bytes & 3 || r->bytes > h->total - at) return 0;
        if (r->type == EMR_EOF) return 1;
        at += r->bytes;
    }
    return 0;
}
EXPORT Handle SetEnhMetaFileBits(u32 bytes, const u8 *data) {
    if (!data || !valid(data, bytes)) return fail_with(13), 0;
    u32 total = ((const Header *)data)->total;
    u8 *own = malloc(total);
    if (!own) return fail_with(8), 0;
    memcpy(own, data, total);
    return meta_keep(own);
}
EXPORT u32 GetEnhMetaFileBits(Handle file, u32 bytes, u8 *out) {
    const Header *h = meta_find(file);
    if (!h) return (u32)fail_with(6);
    if (!out) return h->total;
    if (bytes < h->total) return (u32)fail_with(122);
    memcpy(out, h, h->total);
    return h->total;
}
EXPORT u32 GetEnhMetaFileHeader(Handle file, u32 bytes, void *out) {
    const Header *h = meta_find(file);
    if (!h) return (u32)fail_with(6);
    u32 size = h->bytes < sizeof *h ? h->bytes : sizeof *h;
    if (!out) return size;
    if (bytes < size) size = bytes; // older callers know a shorter header
    memcpy(out, h, size);
    return size;
}
EXPORT u32 GetEnhMetaFileDescriptionW(Handle file, u32 units, u16 *out) {
    const Header *h = meta_find(file);
    if (!h) return (u32)fail_with(6), 0xffffffffu;
    if (!h->title || h->title_at > h->total || h->title > (h->total - h->title_at) / 2) return 0;
    if (!out) return h->title;
    if (units > h->title) units = h->title;
    memcpy(out, (const u8 *)h + h->title_at, 2 * (size_t)units);
    return units;
}
EXPORT u32 GetEnhMetaFilePaletteEntries(Handle file, u32 count, void *out) {
    (void)count, (void)out;
    return meta_find(file) ? 0 : (u32)fail_with(6); // Recorded files never have a palette.
}
EXPORT Handle CopyEnhMetaFileW(Handle file, const u16 *name) {
    const Header *h = meta_find(file);
    if (!h) return fail_with(6), 0;
    if (name && *name && !store(name, h, h->total)) return 0;
    return SetEnhMetaFileBits(h->total, (const u8 *)h);
}
EXPORT Handle CopyEnhMetaFileA(Handle file, const char *name) {
    u16 path[260];
    if (name && !MultiByteToWideChar(0, 0, name, -1, path, 260)) return 0;
    return CopyEnhMetaFileW(file, name ? path : 0);
}
EXPORT Handle GetEnhMetaFileW(const u16 *name) {
    long long size = 0;
    u32 got = 0;
    Handle file = name ? CreateFileW(name, 0x80000000u, 1, 0, 3, 0, 0) : (Handle)-1, result = 0;
    if (file == (Handle)-1) return 0;
    u8 *data = GetFileSizeEx(file, &size) && size >= 88 && size <= MOST ? malloc((size_t)size) : 0;
    if (data && ReadFile(file, data, (u32)size, &got, 0) && got == size) result = SetEnhMetaFileBits(got, data);
    else fail_with(13);
    if (data) free(data);
    CloseHandle(file);
    return result;
}
EXPORT Handle GetEnhMetaFileA(const char *name) {
    u16 path[260];
    return name && MultiByteToWideChar(0, 0, name, -1, path, 260) ? GetEnhMetaFileW(path) : 0;
}
