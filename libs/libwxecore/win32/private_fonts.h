// SPDX-License-Identifier: MIT
// Process-private sfnt files. The caller can discard its input immediately.
// Protect table reads against concurrent removal, never reuse a live handle.
typedef struct PrivateFont {
    struct PrivateFont *next;
    u32 handle, size;
    u8 data[];
} PrivateFont;
static PrivateFont *private_fonts;
static u32 private_serial, private_lock;
static void lock_fonts(void) {
    while (__atomic_exchange_n(&private_lock, 1, __ATOMIC_ACQUIRE))
        __builtin_ia32_pause();
}
static void unlock_fonts(void) { __atomic_store_n(&private_lock, 0, __ATOMIC_RELEASE); }
static u32 sf16(const u8 *p) { return ((u32)p[0] << 8) | p[1]; }
static u32 sf32(const u8 *p) { return (sf16(p) << 16) | sf16(p + 2); }
static const u8 *sf_table(const PrivateFont *f, u32 tag, u32 *len) {
    if (!tag) {
        *len = f->size;
        return f->data;
    }
    for (u32 i = 0; i < sf16(f->data + 4); i++) {
        const u8 *t = f->data + 12 + 16 * i;
        if (sf32(t) == tag) {
            *len = sf32(t + 12);
            return f->data + sf32(t + 8);
        }
    }
    return NULL;
}
static int sf_valid(const PrivateFont *f) {
    const u8 *b = f->data;
    if (sf32(b) != 0x10000 && sf32(b) != 0x4f54544f && sf32(b) != 0x74727565)
        return 0;
    u32 n = sf16(b + 4);
    if (n > (f->size - 12) / 16)
        return 0;
    for (u32 i = 0; i < n; i++) {
        const u8 *t = b + 12 + 16 * i;
        u32 off = sf32(t + 8);
        if (off > f->size || sf32(t + 12) > f->size - off)
            return 0;
    }
    u32 len;
    const u8 *head = sf_table(f, 0x68656164, &len);
    if (!head || len < 54 || sf32(head + 12) != 0x5f0f3cf5)
        return 0;
    const u8 *name = sf_table(f, 0x6e616d65, &len);
    return name && len >= 6 && sf16(name + 2) <= (len - 6) / 12 && sf16(name + 4) <= len;
}
static int sf_face(const PrivateFont *f, const u16 *face) {
    u32 len;
    const u8 *name = sf_table(f, 0x6e616d65, &len);
    if (!name)
        return 0;
    for (u32 i = 0; i < sf16(name + 2); i++) {
        const u8 *r = name + 6 + i * 12;
        u32 platform = sf16(r), id = sf16(r + 6), bytes = sf16(r + 8), off = sf16(name + 4) + sf16(r + 10);
        if ((platform != 0 && platform != 3) || (id != 1 && id != 4 && id != 16) || !bytes || bytes > 62 ||
            (bytes & 1) || off > len || bytes > len - off || face[bytes / 2])
            continue;
        u32 j = 0;
        for (; j < bytes / 2; j++) {
            u32 a = sf16(name + off + 2 * j), b = face[j];
            if (a >= 'A' && a <= 'Z')
                a += 32;
            if (b >= 'A' && b <= 'Z')
                b += 32;
            if (!b || a != b)
                break;
        }
        if (j == bytes / 2)
            return 1;
    }
    return 0;
}
u32 WIN(AddFontMemResourceEx, 16)
    AddFontMemResourceEx(const void *data, u32 size, void *reserved, u32 *count) {
    if (!count)
        return 0;
    *count = 0;
    if (!data || reserved || size < 12 || size > UINT32_MAX - sizeof(PrivateFont))
        return 0;
    PrivateFont *f = malloc(sizeof(*f) + size);
    if (!f)
        return 0;
    f->size = size;
    __builtin_memcpy(f->data, data, size);
    if (!sf_valid(f)) {
        free(f);
        return 0;
    }
    lock_fonts();
    u32 h;
    for (;;) {
        h = 0x4d000000 | (++private_serial & 0xffffff);
        PrivateFont *p = private_fonts;
        while (p && p->handle != h)
            p = p->next;
        if (!p)
            break;
    }
    f->handle = h;
    f->next = private_fonts;
    private_fonts = f;
    unlock_fonts();
    *count = 1;
    return h;
}
int WIN(RemoveFontMemResourceEx, 4) RemoveFontMemResourceEx(u32 h) {
    lock_fonts();
    PrivateFont **at = &private_fonts;
    while (*at && (*at)->handle != h)
        at = &(*at)->next;
    PrivateFont *f = *at;
    if (f)
        *at = f->next;
    unlock_fonts();
    if (!f)
        return 0;
    free(f);
    return 1;
}
u32 WIN(GetFontData, 20) GetFontData(u32 dc, u32 table, u32 offset, void *dst, u32 cap) {
    Context *d = context(dc);
    const LogicalFont *lf = d ? font_object(d->font) : NULL;
    if (!lf)
        return UINT32_MAX;
    u32 result = UINT32_MAX;
    lock_fonts();
    for (PrivateFont *f = private_fonts; f; f = f->next) {
        if (!sf_face(f, lf->face))
            continue;
        u32 len;
        const u8 *src = sf_table(f, __builtin_bswap32(table), &len);
        if (src && offset <= len) {
            result = len - offset;
            if (dst && cap) {
                if (result > cap)
                    result = cap;
                __builtin_memcpy(dst, src + offset, result);
            }
        }
        break;
    }
    unlock_fonts();
    return result;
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
