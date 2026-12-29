// SPDX-License-Identifier: MIT
// Fonts a program adds by the name of their file. Text is still drawn with a
// font of the system, a program reads its own one with GetFontData.
typedef struct FontFile {
    struct FontFile *next;
    u32 handle, flags;
    u16 path[];
} FontFile;
static FontFile *font_files;
extern int __stdcall lstrcmpiW(const u16 *, const u16 *);
extern int __stdcall lstrlenW(const u16 *);
static int add_file_font(const u16 *path, u32 flags, void *reserved) {
    if (!path || !*path || flags & ~0x30u || reserved) { // FR_PRIVATE, FR_NOT_ENUM
        SetLastError(87);
        return 0;
    }
    uintptr_t file = CreateFileW(path, 0x80000000, 1, NULL, 3, 0, 0);
    u32 got = 0, count = 0;
    if (file == UINTPTR_MAX) return 0;
    uint64_t length = 0;
    u32 size = GetFileSizeEx(file, (void *)&length) && length < (64u << 20) ? (u32)length : 0;
    size_t units = (size_t)lstrlenW(path) + 1;
    u8 *data = size && units <= (SIZE_MAX - sizeof(FontFile)) / sizeof(u16) ? malloc(size) : NULL;
    FontFile *entry = data ? malloc(sizeof *entry + units * 2) : NULL;
    if (entry && ReadFile(file, data, size, &got, NULL) && got == size)
        entry->handle = private_add(data, size, NULL, &count);
    CloseHandle(file);
    free(data);
    if (!count) {
        free(entry);
        SetLastError(87);
        return 0;
    }
    entry->flags = flags;
    __builtin_memcpy(entry->path, path, units * 2);
    lock_fonts();
    entry->next = font_files;
    font_files = entry;
    unlock_fonts();
    return (int)count;
}
static int remove_file_font(const u16 *path, u32 flags, void *reserved) {
    lock_fonts();
    FontFile **at = &font_files;
    // PE32 historically removes by path alone. Win64 passes the private flags.
    while (path && !reserved && *at &&
           ((flags && (*at)->flags != flags) || lstrcmpiW((*at)->path, path)))
        at = &(*at)->next;
    FontFile *entry = path && !reserved ? *at : NULL;
    if (entry) *at = entry->next;
    unlock_fonts();
    int ok = entry && private_remove(entry->handle);
    free(entry);
    if (!ok) SetLastError(2);
    return ok;
}
