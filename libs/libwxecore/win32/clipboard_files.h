// SPDX-License-Identifier: MIT
// CF_HDROP carries a DROPFILES header and a double-terminated list.
// The host transfer takes one NUL per path. The kernel maps the drive.
#pragma once
enum { CF_HDROP = 15 };
typedef struct {
    u32 offset, x, y, non_client, wide;
} ClipboardDrop;
_Static_assert(sizeof(ClipboardDrop) == 20, "DROPFILES");

static void *desktop_files(int *busy) {
    u16 *paths = GlobalAlloc(0, CLIP_FILE_UNITS * sizeof(u16));
    if (!paths) return NULL;
    u32 n = clipboard_transfer(CLIP_READ_FILES, paths, CLIP_FILE_UNITS, busy);
    void *h = NULL;
    if (n > 1 && n <= CLIP_FILE_UNITS && paths[0] && !paths[n - 1]) {
        h = GlobalAlloc(2, sizeof(ClipboardDrop) + (n + 1) * sizeof(u16));
        ClipboardDrop *drop = h ? GlobalLock(h) : NULL;
        if (drop) {
            *drop = (ClipboardDrop){sizeof *drop, 0, 0, 0, 1};
            u16 *out = (u16 *)(drop + 1);
            for (u32 i = 0; i < n; ++i) out[i] = paths[i];
            out[n] = 0;
            GlobalUnlock(h);
        } else if (h) {
            GlobalFree(h);
            h = NULL;
        }
    }
    GlobalFree(paths);
    return h;
}

// Stop only at a pair of NULs within the global block. Allocation padding
// beyond that pair is not part of the list.
static u32 send_paths(const ClipboardDrop *drop, size_t size, int *busy) {
    if (size < sizeof *drop || drop->offset < sizeof *drop || drop->offset >= size) return 0;
    const char *names = (const char *)drop + drop->offset;
    size_t bytes = size - drop->offset;
    if (drop->wide) {
        if (drop->offset & 1) return 0;
        const u16 *p = (const u16 *)names;
        size_t units = bytes / sizeof(u16);
        if (!units || !p[0]) return 0;
        for (u32 n = 1; n <= CLIP_FILE_UNITS && n < units; ++n)
            if (!p[n] && !p[n - 1]) return clipboard_transfer(CLIP_WRITE_FILES, (void *)p, n, busy);
        return 0;
    }
    if (!names[0]) return 0;
    for (u32 n = 1; n <= CLIP_FILE_UNITS && n < bytes; ++n) {
        if (names[n] || names[n - 1]) continue;
        u16 *wide = GlobalAlloc(0, CLIP_FILE_UNITS * sizeof(u16));
        if (!wide) return 0;
        int units = MultiByteToWideChar(0, 0, names, n, wide, CLIP_FILE_UNITS);
        u32 seq = units > 0 ? clipboard_transfer(CLIP_WRITE_FILES, wide, units, busy) : 0;
        GlobalFree(wide);
        return seq;
    }
    return 0;
}

static u32 publish_files(void *h, int *busy) {
    size_t size = GlobalSize(h);
    const ClipboardDrop *drop = GlobalLock(h);
    if (!drop) return 0;
    u32 sequence = send_paths(drop, size, busy);
    GlobalUnlock(h);
    return sequence;
}
