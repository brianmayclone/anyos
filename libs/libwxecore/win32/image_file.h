// SPDX-License-Identifier: MIT
// Icons and pointers from files (LR_LOADFROMFILE). A directory entry has 16
// bytes with a file offset instead of the resource ID of a PE group. For a
// pointer it holds the hot spot where an icon has planes and depth.
// Included by icons.c.
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);

static Icon *image_from(const u8 *p, u32 n, int cursor, u32 w, u32 h, u32 flags) {
    if (n < 22 || dword(p) != (cursor ? 0x20000u : 0x10000u)) return NULL;
    u32 count = word(p + 4), limit = cursor ? 128 : 256;
    if (!count || count > (n - 6) / 16) return NULL;
    if (!w) w = flags & 64 ? (u32)GetSystemMetrics(cursor ? 13 : 11) : (p[6] ? p[6] : 256u);
    if (!h) h = flags & 64 ? (u32)GetSystemMetrics(cursor ? 14 : 12) : (p[7] ? p[7] : 256u);
    if (!w || !h || w > limit || h > limit) return NULL;
    u32 score = UINT32_MAX;
    const u8 *best = NULL;
    for (u32 k = 0; k < count; ++k) {
        const u8 *e = p + 6 + 16 * k;
        u32 offset = dword(e + 12), size = dword(e + 8);
        if (size < 20 || offset < 6 + count * 16 || offset > n || size > n - offset) continue;
        const u8 *image = p + offset;
        u32 depth = dword(image) == 40 ? word(image + 14) : 32; // a PNG has full color
        u32 x = e[0] ? e[0] : 256, y = e[1] ? e[1] : 256;
        u32 diff = (x > w ? x - w : w - x) + (y > h ? y - h : h - y);
        u32 rank = (x < w || y < h ? 65536 : 0) + diff * 64 + 32 - (depth > 32 ? 0 : depth);
        if (rank < score) {
            score = rank;
            best = e;
        }
    }
    if (!best) return NULL;
    const u8 *image = p + dword(best + 12);
    u32 sw = best[0] ? best[0] : 256, sh = best[1] ? best[1] : 256;
    Icon *i = decode(image, dword(best + 8), w, h, sw, sh, 0, 0);
    if (i && cursor) finish_cursor(i, image, word(best + 4), word(best + 6), sw, sh);
    return i;
}

// An animated pointer is a RIFF file "ACON" whose list "fram" holds complete
// pointer files. It stands still here and shows the first of them.
static const u8 *first_frame(const u8 *p, u32 n, u32 *size) {
    if (n < 12 || dword(p) != 0x46464952 || dword(p + 8) != 0x4e4f4341) return NULL;
    for (u32 at = 12; n - at >= 8;) {
        u32 id = dword(p + at), length = dword(p + at + 4);
        at += 8;
        if (length > n - at) return NULL;
        if (id == 0x5453494c && length >= 4 && dword(p + at) == 0x6d617266) { // LIST fram
            n = at + length;
            at += 4;
            continue;
        }
        if (id == 0x6e6f6369) { // icon
            *size = length;
            return p + at;
        }
        length += length & 1;
        if (length > n - at) return NULL;
        at += length;
    }
    return NULL;
}

static uintptr_t load_image_file(const u16 *name, int cursor, int w, int h, u32 flags) {
    if ((uintptr_t)name <= 65535 || w < 0 || h < 0 || (flags & ~0x8050u)) {
        SetLastError(87);
        return 0;
    }
    uintptr_t file = CreateFileW(name, 0x80000000u, 1, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX) return 0;
    int64_t n;
    u32 got;
    Icon *image = NULL;
    if (GetFileSizeEx(file, &n) && n >= 22 && n <= 16 * 1024 * 1024) {
        u8 *data = malloc((u32)n);
        if (data && ReadFile(file, data, (u32)n, &got, NULL) && got == (u32)n) {
            u32 size = 0;
            const u8 *frame = cursor ? first_frame(data, got, &size) : NULL;
            image = frame ? image_from(frame, size, 1, (u32)w, (u32)h, flags)
                          : image_from(data, got, cursor, (u32)w, (u32)h, flags);
        }
        free(data);
    }
    CloseHandle(file);
    if (!image) {
        SetLastError(13);
        return 0;
    }
    return publish(image, 0);
}
#ifndef _M_IX86
__declspec(dllexport) uintptr_t LoadCursorFromFileW(const u16 *path) { return load_image_file(path, 1, 0, 0, 0x50); }
__declspec(dllexport) uintptr_t LoadCursorFromFileA(const char *path) {
    u16 wide[260];
    if (path && !MultiByteToWideChar(0, 0, path, -1, wide, 260)) return 0;
    return LoadCursorFromFileW(path ? wide : NULL);
}
#endif
