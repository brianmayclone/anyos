// SPDX-License-Identifier: MIT
// SHGetStockIconInfo for PE32 and PE32+: the icons of anyOS on drive C for
// kinds of files and folders, and the drawn ones for signs. Windows has more;
// those fail, so that a program can take its own.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif
enum { PATH = 260, SMALL = 1, SHELL_SIZE = 4, ICON = 0x100, INDEX = 0x4000, OVERLAY = 0x8000, SELECTED = 0x10000 };
enum { BAD_ARGUMENT = 0x80070057u, NOT_FOUND = 0x80070002u, IDS = 181 };

typedef struct {
    uintptr_t icon;
    u32 index, attributes;
    u16 name[PATH], type[80];
} FileInfo;
typedef struct {
    u32 size;
    uintptr_t icon;
    int list_index, index;
    u16 path[PATH];
} StockIcon;
_Static_assert(sizeof(StockIcon) == (sizeof(uintptr_t) == 8 ? 544 : 536), "SHSTOCKICONINFO size");
uintptr_t API SHGetFileInfoW(const u16 *, u32, FileInfo *, u32, u32);
uintptr_t API LoadImageW(uintptr_t, const u16 *, u32, int, int, u32);
int API GetSystemMetrics(int);

static const struct { uint8_t id; u16 name[12]; } files[] = {
    {0, L"default"}, {1, L"document"}, {2, L"program"}, {3, L"folder"}, {4, L"folder"},
    {71, L"audio"}, {72, L"image"}, {73, L"video"}, {82, L"package"}, {105, L"archive"},
};
static const struct { uint8_t id; u16 stock; } signs[] = {
    {23, 32514}, {77, 32518}, {78, 32515}, {79, 32516}, {80, 32513}, // help, shield, warning, information, error
};

u32 WIN(SHGetStockIconInfo, 12) SHGetStockIconInfo(u32 id, u32 flags, StockIcon *out) {
    if (!out || out->size != sizeof *out || id >= IDS) return BAD_ARGUMENT;
    out->icon = 0, out->list_index = -1, out->index = 0, out->path[0] = 0;
    for (u32 i = 0; i < sizeof signs / sizeof *signs; ++i) {
        if (signs[i].id != id) continue;
        // Drawn, so it has neither a file nor a place in the image list.
        if (!(flags & ICON) || flags & INDEX) return NOT_FOUND;
        int metric = flags & SMALL ? 49 : 11;
        out->icon = LoadImageW(0, (const u16 *)(uintptr_t)signs[i].stock, 1, GetSystemMetrics(metric),
                               GetSystemMetrics(metric + 1), 0);
        return out->icon ? 0 : 0x80004005;
    }
    for (u32 i = 0; i < sizeof files / sizeof *files; ++i) {
        if (files[i].id != id) continue;
        static const u16 folder[] = L"C:\\Windows\\WXEIcons\\", ending[] = L".ico";
        u16 path[64];
        u32 n = 0;
        for (const u16 *s = folder; *s; ++s) path[n++] = *s;
        for (const u16 *s = files[i].name; *s; ++s) path[n++] = *s;
        for (const u16 *s = ending; *s; ++s) path[n++] = *s;
        path[n] = 0;
        FileInfo info;
        info.icon = 0, info.index = 0;
        u32 wanted = flags & (SMALL | SHELL_SIZE | ICON | INDEX | OVERLAY | SELECTED);
        if (flags & (ICON | INDEX) && !SHGetFileInfoW(path, 0, &info, sizeof info, wanted & ~(u32)OVERLAY))
            return NOT_FOUND;
        out->icon = info.icon;
        if (flags & INDEX) out->list_index = (int)info.index;
        for (u32 k = 0; k <= n; ++k) out->path[k] = path[k];
        return 0;
    }
    return NOT_FOUND;
}
