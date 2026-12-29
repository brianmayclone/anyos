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

extern u32 __stdcall CreateFileW(const u16 *, u32, u32, void *, u32, u32, u32);
extern int __stdcall ReadFile(u32, void *, u32, u32 *, void *);
extern u32 __stdcall GetFileSize(u32, u32 *);
extern int __stdcall CloseHandle(u32);
static u32 private_file_size(uintptr_t file) {
    u32 high = 0, size = GetFileSize(file, &high);
    return high ? 0 : size;
}
#include "private_font_files.h"

int WIN(AddFontResourceExW, 12) AddFontResourceExW(const u16 *path, u32 flags, void *reserved) {
    return add_file_font(path, flags, reserved);
}
int WIN(RemoveFontResourceExW, 12) RemoveFontResourceExW(const u16 *path, u32 flags, void *reserved) {
    (void)flags;
    return remove_file_font(path, reserved);
}
