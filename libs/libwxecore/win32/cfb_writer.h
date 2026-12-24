// SPDX-License-Identifier: MIT
// CFB v3. The caller owns the input and frees the returned image.
#pragma once
#include <stdint.h>
#include <stddef.h>

typedef struct {
    uint16_t name[32];
    const uint8_t *data;
    uint32_t size;
    uint32_t parent; // 0 for root, otherwise the 1-based ID of an earlier storage
    uint32_t storage; // 1 for storage, 0 for stream
} CfbItem;

extern uint16_t wxe_uppercase(uint16_t);

#define CFB_PAYLOAD_LIMIT (4u * 1024 * 1024)
#define CFB_ENTRY_LIMIT 8192u
#define CFB_END 0xfffffffeu
#define CFB_FREE 0xffffffffu
#define CFB_FAT 0xfffffffdu

static void cfb_put16(uint8_t *p, uint16_t v) {
    p[0] = (uint8_t)v;
    p[1] = (uint8_t)(v >> 8);
}

static void cfb_put32(uint8_t *p, uint32_t v) {
    cfb_put16(p, (uint16_t)v);
    cfb_put16(p + 2, (uint16_t)(v >> 16));
}

static int cfb_compare(const uint16_t *a, const uint16_t *b) {
    int diff = 0;
    for (; *a && *b; ++a, ++b) {
        if (!diff) diff = (int)wxe_uppercase(*a) - (int)wxe_uppercase(*b);
    }
    // CFB first compares the lengths including the UTF-16 terminator.
    return *a ? 1 : *b ? -1 : diff;
}

static void cfb_entry(uint8_t *entry, const uint16_t *name, uint32_t start, uint32_t size) {
    unsigned i = 0;
    while (name[i]) {
        cfb_put16(entry + i * 2, name[i]);
        ++i;
    }
    cfb_put16(entry + 64, (uint16_t)(2 * (i + 1)));
    entry[66] = 2;  // STGTY_STREAM
    cfb_put32(entry + 116, start);
    cfb_put32(entry + 120, size);
}

// Median splits yield leaves on at most two adjacent levels. Only nodes on
// the deepest level are red, so all paths have the same black height.
static uint32_t cfb_tree(uint8_t *dir, const uint32_t *ids, unsigned n, unsigned depth) {
    if (!n) return CFB_FREE;
    unsigned mid = n / 2;
    uint32_t id = ids[mid];
    uint8_t *entry = dir + 128 * id;
    entry[67] = depth != 0;
    if (mid) cfb_put32(entry + 68, cfb_tree(dir, ids, mid, depth - 1));
    if (n > mid + 1)
        cfb_put32(entry + 72, cfb_tree(dir, ids + mid + 1, n - mid - 1, depth - 1));
    return id;
}

static void cfb_chain(uint8_t *table, uint32_t first, uint32_t count) {
    for (uint32_t i = 0; i < count; ++i)
        cfb_put32(table + 4 * (first + i), i + 1 == count ? CFB_END : first + i + 1);
}

// ids has room for count entries: the items sorted by storage and name.
static uint32_t cfb_build(const CfbItem *items, uint32_t count, uint32_t *ids, uint8_t **out, uint32_t *len) {
    uint32_t bytes = 0, mini = 0, regular = 0;
    for (uint32_t i = 0; i < count; ++i) {
        const CfbItem *it = items + i;
        if (it->storage > 1 || (it->storage && it->size) || it->parent > i ||
            (it->parent && !items[it->parent - 1].storage))
            return 0x80030057u; // STG_E_INVALIDPARAMETER
        if (it->size > CFB_PAYLOAD_LIMIT - bytes) return 0x80030070u;
        if (it->size && !it->data) return 0x80030009u;
        bytes += it->size;
        unsigned n = 0;
        while (n < 32 && it->name[n]) {
            uint16_t c = it->name[n++];
            if (c == '/' || c == '\\' || c == '!' || c == ':') return 0x800300fcu;
        }
        if (!n || n == 32) return 0x800300fcu; // STG_E_INVALIDNAME
        uint32_t j = i;
        while (j) {
            const CfbItem *prev = items + ids[j - 1] - 1;
            int cmp = (int)it->parent - (int)prev->parent;
            if (!cmp) cmp = cfb_compare(it->name, prev->name);
            if (!cmp) return 0x80030050u; // STG_E_FILEALREADYEXISTS
            if (cmp > 0) break;
            ids[j] = ids[j - 1];
            --j;
        }
        ids[j] = i + 1;
        if (it->size < 4096) mini += (it->size + 63) / 64;
        else regular += (it->size + 511) / 512;
    }

    // Sector order: directory, miniFAT, root mini stream, regular data, FAT.
    // Each FAT sector consumes one entry itself. Even the maximum payload
    // and padding fit within the header's 109 DIFAT slots.
    uint32_t dirs = (count + 4) / 4, mf = (mini + 127) / 128, root = (mini + 7) / 8;
    uint32_t fat_id = dirs + mf + root + regular;
    uint32_t fats = (fat_id + 126) / 127;
    uint32_t size = (1 + fat_id + fats) * 512;
    uint8_t *file = malloc(size);
    if (!file) return 0x80030008u; // STG_E_INSUFFICIENTMEMORY
    __builtin_memset(file, 0, size);
    static const uint8_t magic[] = {0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1};
    __builtin_memcpy(file, magic, 8);
    cfb_put16(file + 24, 0x3e);
    cfb_put16(file + 26, 3);
    cfb_put16(file + 28, 0xfffe);
    cfb_put16(file + 30, 9);
    cfb_put16(file + 32, 6);
    cfb_put32(file + 44, fats);
    cfb_put32(file + 56, 4096);
    cfb_put32(file + 60, mf ? dirs : CFB_END);
    cfb_put32(file + 64, mf);
    cfb_put32(file + 68, CFB_END);
    __builtin_memset(file + 76, 0xff, 436);

    uint8_t *dir = file + 512, *small = dir + dirs * 512;
    uint8_t *pool = small + mf * 512, *fat = dir + fat_id * 512;
    __builtin_memset(fat, 0xff, fats * 512);
    __builtin_memset(small, 0xff, mf * 512);
    for (uint32_t i = 0; i < fats; ++i) {
        cfb_put32(file + 76 + 4 * i, fat_id + i);
        cfb_put32(fat + 4 * (fat_id + i), CFB_FAT);
    }
    cfb_chain(fat, 0, dirs);
    cfb_chain(fat, dirs, mf);
    cfb_chain(fat, dirs + mf, root);
    for (uint32_t i = 0; i < dirs * 4; ++i)
        __builtin_memset(dir + i * 128 + 68, 0xff, 12); // left, right, child = NOSTREAM

    static const uint16_t root_name[] = {'R','o','o','t',' ','E','n','t','r','y',0};
    cfb_entry(dir, root_name, root ? dirs + mf : CFB_END, mini * 64);
    dir[66] = 5;
    dir[67] = 1;
    // Sorted IDs group siblings, so each storage owns an independent tree.
    // Empty storages retain NOSTREAM in their child field.
    for (unsigned end = 0; end < count;) {
        unsigned begin = end;
        unsigned parent = items[ids[begin] - 1].parent;
        do { ++end; } while (end < count && items[ids[end] - 1].parent == parent);
        unsigned siblings = end - begin, depth = 0;
        for (unsigned n = siblings; n > 1; n /= 2) ++depth;
        cfb_put32(dir + 128 * parent + 76,
                  cfb_tree(dir, ids + begin, siblings, siblings == 1 ? 1 : depth));
    }

    uint32_t next_mini = 0, next_sector = dirs + mf + root;
    for (uint32_t i = 0; i < count; ++i) {
        const CfbItem *it = items + i;
        uint8_t *entry = dir + (i + 1) * 128;
        if (it->storage) {
            cfb_entry(entry, it->name, 0, 0);
            entry[66] = 1; // STGTY_STORAGE
            continue;
        }
        uint32_t first = CFB_END;
        if (it->size >= 4096) {
            uint32_t n = (it->size + 511) / 512;
            first = next_sector;
            cfb_chain(fat, first, n);
            __builtin_memcpy(dir + first * 512, it->data, it->size);
            next_sector += n;
        } else if (it->size) {
            uint32_t n = (it->size + 63) / 64;
            first = next_mini;
            cfb_chain(small, first, n);
            __builtin_memcpy(pool + first * 64, it->data, it->size);
            next_mini += n;
        }
        cfb_entry(entry, it->name, first, it->size);
    }
    *out = file;
    *len = size;
    return 0;
}

static uint32_t cfb_encode(const CfbItem *items, uint32_t count, uint8_t **out, uint32_t *len) {
    if (out) *out = NULL;
    if (len) *len = 0;
    if (!out || !len || (count && !items)) return 0x80030009u; // STG_E_INVALIDPOINTER
    if (count > CFB_ENTRY_LIMIT) return 0x80030070u; // STG_E_MEDIUMFULL
    uint32_t *ids = malloc((count + 1) * sizeof *ids);
    if (!ids) return 0x80030008u; // STG_E_INSUFFICIENTMEMORY
    uint32_t hr = cfb_build(items, count, ids, out, len);
    free(ids);
    return hr;
}
