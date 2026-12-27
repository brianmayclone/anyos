// SPDX-License-Identifier: MIT
// Icons of a program, library or .ico file on disk. The file is only read,
// never loaded, so its architecture does not matter.
#ifndef _M_IX86
DISPATCH_IMPORT uintptr_t CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int GetFileSizeEx(uintptr_t, int64_t *);
DISPATCH_IMPORT int ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int CloseHandle(uintptr_t);
#endif

typedef struct {
    u8 *bytes;
    u32 length;
    u32 base, limit;  // resource section in the file
    u32 address;      // and its RVA
} IconFile;

// A range of the file, or NULL.
static const u8 *file_range(const IconFile *f, u32 at, u32 n) {
    return at <= f->length && n <= f->length - at ? f->bytes + at : NULL;
}

static int open_icon_file(const u16 *name, IconFile *f) {
    *f = (IconFile){0};
    uintptr_t file = CreateFileW(name, 0x80000000u, 5, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX) return 0;
    int64_t n;
    u32 got = 0;
    if (GetFileSizeEx(file, &n) && n >= 22 && n <= 256 * 1024 * 1024) {
        f->bytes = malloc((u32)n);
        if (f->bytes && ReadFile(file, f->bytes, (u32)n, &got, NULL) && got == (u32)n) f->length = got;
    }
    CloseHandle(file);
    if (f->length) return 1;
    free(f->bytes);
    f->bytes = NULL;
    return 0;
}

// Find the section that holds the resource directory of a PE file.
static int find_resources(IconFile *f) {
    const u8 *p = file_range(f, 0, 64);
    if (!p || word(p) != 0x5a4d) return 0;
    u32 pe = dword(p + 60);
    if (pe > f->length || !(p = file_range(f, pe, 24)) || dword(p) != 0x4550) return 0;
    u32 sections = word(p + 6), optional = word(p + 20);
    const u8 *header = file_range(f, pe + 24, optional);
    if (!header || optional < 96) return 0;
    u32 table = word(header) == 0x20b ? 112 : 96;
    if (optional < table + 24) return 0;
    u32 rva = dword(header + table + 16);
    if (!rva) return 0;
    for (u32 i = 0; i < sections; ++i) {
        const u8 *s = file_range(f, pe + 24 + optional + 40 * i, 40);
        if (!s) return 0;
        u32 start = dword(s + 12), size = dword(s + 16), raw = dword(s + 20);
        if (rva < start || rva - start >= size || !file_range(f, raw, size)) continue;
        f->base = raw + (rva - start);
        f->limit = size - (rva - start);
        f->address = rva;
        return 1;
    }
    return 0;
}
static const u8 *resource_range(const IconFile *f, u32 at, u32 n) {
    return at <= f->limit && n <= f->limit - at ? f->bytes + f->base + at : NULL;
}

// The entry with this id, or the one at a position if `id` is zero.
static const u8 *directory_entry(const IconFile *f, u32 directory, u32 id, u32 position, u32 *count) {
    const u8 *d = resource_range(f, directory, 16);
    if (!d) return NULL;
    u32 total = word(d + 12) + word(d + 14);
    if (count) *count = total;
    const u8 *entries = resource_range(f, directory + 16, total * 8);
    if (!entries) return NULL;
    if (!id) return position < total ? entries + 8 * position : NULL;
    for (u32 i = 0; i < total; ++i)
        if (dword(entries + 8 * i) == id) return entries + 8 * i;
    return NULL;
}
static u32 type_directory(const IconFile *f, u32 type) {
    const u8 *entry = directory_entry(f, 0, type, 0, NULL);
    return entry && dword(entry + 4) >> 31 ? dword(entry + 4) & 0x7fffffff : 0;
}
// Data of a resource in its first language.
static const u8 *resource_data(const IconFile *f, u32 type, u32 id, u32 position, u32 *length) {
    u32 directory = type_directory(f, type);
    const u8 *entry = directory ? directory_entry(f, directory, id, position, NULL) : NULL;
    if (!entry || !(dword(entry + 4) >> 31)) return NULL;
    entry = directory_entry(f, dword(entry + 4) & 0x7fffffff, 0, 0, NULL);
    if (!entry || dword(entry + 4) >> 31) return NULL;
    const u8 *data = resource_range(f, dword(entry + 4), 16);
    if (!data || dword(data) < f->address) return NULL;
    *length = dword(data + 4);
    return resource_range(f, dword(data) - f->address, *length);
}

static u32 icon_count(const IconFile *f) {
    u32 count = 0, directory;
    if (dword(f->bytes) == 0x10000) return 1;
    if (!f->limit || !(directory = type_directory(f, 14))) return 0;
    directory_entry(f, directory, 0, 0, &count);
    return count;
}

// A .ico entry is two bytes longer than one of a resource group and names a
// file offset instead of an id.
static uintptr_t file_icon64(const IconFile *f, int index, u32 w, u32 h) {
    int standalone = dword(f->bytes) == 0x10000;
    u32 length = f->length, step = standalone ? 16 : 14;
    const u8 *group = f->bytes;
    if (standalone && index) return 0;
    if (!standalone) group = resource_data(f, 14, index < 0 ? 0u - (u32)index : 0, index < 0 ? 0 : (u32)index, &length);
    if (!group || length < 6 || dword(group) != 0x10000) return 0;
    u32 count = word(group + 4), score = UINT32_MAX;
    if (!count || count > (length - 6) / step) return 0;
    const u8 *best = NULL;
    for (u32 i = 0; i < count; ++i) {
        const u8 *e = group + 6 + step * i;
        u32 x = e[0] ? e[0] : 256, y = e[1] ? e[1] : 256;
        u32 difference = (x > w ? x - w : w - x) + (y > h ? y - h : h - y);
        u32 rank = (x < w || y < h ? 1024 : 0) + difference * 2 + (word(e + 6) != 32);
        if (rank < score) {
            score = rank;
            best = e;
        }
    }
    u32 bytes = dword(best + 8);
    const u8 *image = standalone ? file_range(f, dword(best + 12), bytes)
                                 : resource_data(f, 3, word(best + 12), 0, &bytes);
    if (!image) return 0;
    Icon *icon = decode(image, bytes, w, h, best[0] ? best[0] : 256, best[1] ? best[1] : 256, 0, 0);
    return icon ? publish(icon, 0) : 0;
}

// Returns the number of icons of the file if no icon is requested, otherwise
// the number of extracted ones. A negative index names a resource id.
uintptr_t wxe_file_icon(const u16 *name, int index, int width, int height) {
    IconFile f;
    if (!open_icon_file(name, &f)) return 0;
    if (dword(f.bytes) != 0x10000) find_resources(&f);
    uintptr_t icon = file_icon64(&f, index, width, height);
    free(f.bytes);
    return icon;
}
u32 WIN(ExtractIconExW, 20) ExtractIconExW(const u16 *name, int index, uintptr_t *large, uintptr_t *small, u32 count) {
    IconFile f;
    if (!name) {
        SetLastError(87);
        return UINT32_MAX;
    }
    if (!open_icon_file(name, &f)) return UINT32_MAX;
    if (dword(f.bytes) != 0x10000) find_resources(&f);
    u32 result = 0;
    if (index == -1 && !large && !small) {
        result = icon_count(&f);
    } else {
        for (u32 i = 0; i < count && (large || small); ++i) {
            int which = index < 0 ? index - (int)i : index + (int)i;
            uintptr_t big = large ? file_icon64(&f, which, GetSystemMetrics(11), GetSystemMetrics(12)) : 0;
            uintptr_t little = small ? file_icon64(&f, which, GetSystemMetrics(49), GetSystemMetrics(50)) : 0;
            if (large) large[i] = big;
            if (small) small[i] = little;
            result += big || little;
        }
    }
    free(f.bytes);
    return result;
}
u32 WIN(ExtractIconExA, 20) ExtractIconExA(const char *name, int index, uintptr_t *large, uintptr_t *small, u32 count) {
    u16 path[520];
    if (!name || !MultiByteToWideChar(0, 0, name, -1, path, 520)) return UINT32_MAX;
    return ExtractIconExW(path, index, large, small, count);
}
uintptr_t WIN(ExtractIconW, 12) ExtractIconW(uintptr_t instance, const u16 *name, u32 index) {
    (void)instance;
    if (index == UINT32_MAX) {
        u32 count = ExtractIconExW(name, -1, NULL, NULL, 0);
        return count == UINT32_MAX ? 0 : count;
    }
    uintptr_t icon = 0;
    return ExtractIconExW(name, (int)index, &icon, NULL, 1) == UINT32_MAX ? 0 : icon;
}
