// SPDX-License-Identifier: MIT
#include "private_font_store.h"

u32 WIN(AddFontMemResourceEx, 16)
    AddFontMemResourceEx(const void *data, u32 size, void *reserved, u32 *count) {
    return private_add(data, size, reserved, count);
}
int WIN(RemoveFontMemResourceEx, 4) RemoveFontMemResourceEx(u32 h) {
    return private_remove(h);
}
u32 WIN(GetFontData, 20) GetFontData(u32 dc, u32 table, u32 offset, void *dst, u32 cap) {
    Context *d = context(dc);
    const LogicalFont *lf = d ? font_object(d->font) : NULL;
    if (!lf)
        return UINT32_MAX;
    int matched;
    return private_data(lf->face, table, offset, dst, cap, &matched);
}

// Fonts a program adds by the name of their file. Text is still drawn with a
// font of the system, a program reads its own one with GetFontData.
typedef struct FontFile {
    struct FontFile *next;
    u32 handle;
    u16 path[];
} FontFile;
static FontFile *font_files;
extern u32 __stdcall CreateFileW(const u16 *, u32, u32, void *, u32, u32, u32);
extern int __stdcall ReadFile(u32, void *, u32, u32 *, void *);
extern u32 __stdcall GetFileSize(u32, u32 *);
extern int __stdcall CloseHandle(u32);
extern int __stdcall lstrcmpiW(const u16 *, const u16 *);
extern int __stdcall lstrlenW(const u16 *);
int WIN(AddFontResourceExW, 12) AddFontResourceExW(const u16 *path, u32 flags, void *reserved) {
    if (!path || !*path || flags & ~0x30u || reserved) { // FR_PRIVATE, FR_NOT_ENUM
        SetLastError(87);
        return 0;
    }
    u32 file = CreateFileW(path, 0x80000000, 1, NULL, 3, 0, 0), high = 0, got = 0, count = 0;
    if (file == UINT32_MAX) return 0;
    u32 size = GetFileSize(file, &high), units = (u32)lstrlenW(path) + 1;
    u8 *data = !high && size && size < 64 << 20 ? malloc(size) : NULL;
    FontFile *entry = data ? malloc(sizeof *entry + units * 2) : NULL;
    if (entry && ReadFile(file, data, size, &got, NULL) && got == size)
        entry->handle = AddFontMemResourceEx(data, size, NULL, &count);
    CloseHandle(file);
    free(data);
    if (!count) {
        free(entry);
        SetLastError(87);
        return 0;
    }
    __builtin_memcpy(entry->path, path, units * 2);
    lock_fonts();
    entry->next = font_files;
    font_files = entry;
    unlock_fonts();
    return (int)count;
}
int WIN(RemoveFontResourceExW, 12) RemoveFontResourceExW(const u16 *path, u32 flags, void *reserved) {
    (void)flags;
    lock_fonts();
    FontFile **at = &font_files;
    while (path && !reserved && *at && lstrcmpiW((*at)->path, path)) at = &(*at)->next;
    FontFile *entry = path && !reserved ? *at : NULL;
    if (entry) *at = entry->next;
    unlock_fonts();
    int ok = entry && RemoveFontMemResourceEx(entry->handle);
    free(entry);
    if (!ok) SetLastError(2);
    return ok;
}
