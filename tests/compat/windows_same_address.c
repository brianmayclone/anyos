// SPDX-License-Identifier: MIT
// Two libraries of the system whose files name overlapping addresses. Both
// must load, apart from each other, and every relocated pointer must lead into
// its own library, also on pages that are only read now.
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef unsigned long long u64;
__declspec(dllimport) void ExitProcess(u32);
__declspec(dllimport) void *LoadLibraryA(const char *);

struct image {
    u64 base, size;
    u32 pointers;
};

static u32 at(const u8 *p) { return *(const u32 *)p; }

static int check(const char *name, struct image *out) {
    u8 *base = LoadLibraryA(name);
    if (!base) return 1;
    const u8 *pe = base + at(base + 60);
    if (at(pe) != 0x4550 || *(const u16 *)(pe + 24) != 0x20b) return 2;
    out->base = (u64)base;
    out->size = at(pe + 24 + 56);
    const u8 *block = base + at(pe + 24 + 112 + 5 * 8), *end = block + at(pe + 24 + 112 + 5 * 8 + 4);
    while (block + 8 <= end) {
        u32 page = at(block), length = at(block + 4);
        if (length < 8 || block + length > end) return 3;
        for (const u8 *entry = block + 8; entry < block + length; entry += 2) {
            u16 value = *(const u16 *)entry;
            if (value >> 12 != 10) continue;
            u64 pointer = *(const u64 *)(base + page + (value & 0xfff));
            if (pointer < out->base || pointer > out->base + out->size) return 4;
            out->pointers++;
        }
        block += length;
    }
    return out->pointers ? 0 : 5;
}

void mainCRTStartup(void) {
    struct image a = {0}, b = {0};
    int r = check("wxe-vulkan.dll", &a);
    if (r) ExitProcess(r);
    r = check("wxe_gallium_wgl.dll", &b);
    if (r) ExitProcess(10 + r);
    if (a.base < b.base + b.size && b.base < a.base + a.size) ExitProcess(20);
    ExitProcess(0);
}
