// SPDX-License-Identifier: MIT
// Reads and writes the file format of compound files, versions 3 and 4.
// Nothing in a file is trusted: every chain is bounded by the file itself.
#include "storage.h"

enum { MINI_SHIFT = 6, MINI_LIMIT = 4096, ENTRY = 128, NO_ENTRY = -1 };
#define MAX_SECTOR 0xfffffffau
#define DIF_SECTOR 0xfffffffcu
#define FAT_SECTOR 0xfffffffdu
#define END_OF_CHAIN 0xfffffffeu
#define FREE_SECTOR 0xffffffffu
static const u8 magic[8] = {0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1};

static u32 get16(const u8 *p) { return p[0] | p[1] << 8; }
static u32 get32(const u8 *p) { return get16(p) | get16(p + 2) << 16; }
static void put16(u8 *p, u32 v) { p[0] = (u8)v; p[1] = (u8)(v >> 8); }
static void put32(u8 *p, u32 v) { put16(p, v); put16(p + 2, v >> 16); }
static void put64(u8 *p, u64 v) { put32(p, (u32)v); put32(p + 4, (u32)(v >> 32)); }

// The last sector of a file may be incomplete. The missing part reads as zero.
static u32 read_sectors(StgFile *f, u32 first, u32 count, u8 *out) {
    if (first >= f->sectors || count > f->sectors - first) return STG_E_CORRUPT;
    u64 at = ((u64)first + 1) << f->shift, left = (u64)count << f->shift;
    while (left) {
        u32 n = left > 1u << 20 ? 1u << 20 : (u32)left, done = 0;
        u32 hr = f->store->read(f->store, at, out, n, &done);
        if (hr & 0x80000000u) return hr;
        if (!done) {
            __builtin_memset(out, 0, (size_t)left);
            break;
        }
        at += done;
        out += done;
        left -= done;
    }
    return 0;
}
// Reads bytes of a chain; neighbouring sectors go in one request.
static u32 read_chain(StgFile *f, u32 sector, u8 *out, u64 bytes) {
    u64 left = (bytes + ((u64)1 << f->shift) - 1) >> f->shift;
    if (left > f->sectors) return STG_E_CORRUPT;
    while (left) {
        u32 run = 1;
        if (sector >= f->fat_count) return STG_E_CORRUPT;
        u32 next = f->fat[sector];
        while (run < left && next == sector + run && next < f->fat_count) {
            next = f->fat[next];
            ++run;
        }
        u32 hr = read_sectors(f, sector, run, out);
        if (hr) return hr;
        out += (size_t)run << f->shift;
        left -= run;
        sector = next;
    }
    return 0;
}
static u32 chain_length(StgFile *f, u32 sector, u32 *out) {
    u32 n = 0;
    while (sector != END_OF_CHAIN) {
        if (sector >= f->fat_count || n >= f->sectors) return STG_E_CORRUPT;
        sector = f->fat[sector];
        ++n;
    }
    *out = n;
    return 0;
}
static void to_words(u32 *words, u32 count) {
    for (u32 i = 0; i < count; ++i) words[i] = get32((u8 *)(words + i));
}
static u32 load_fat(StgFile *f, const u8 *header) {
    u32 per = 1u << (f->shift - 2), count = get32(header + 44), done = 0;
    if (!count || count > f->sectors) return STG_E_CORRUPT;
    f->fat = stg_alloc((size_t)count << f->shift);
    u32 *difat = stg_alloc((size_t)1 << f->shift);
    u32 hr = f->fat && difat ? 0 : STG_E_NOMEM;
    for (u32 i = 0; !hr && i < 109 && done < count; ++i)
        hr = read_sectors(f, get32(header + 76 + 4 * i), 1, (u8 *)f->fat + ((size_t)done++ << f->shift));
    for (u32 next = get32(header + 68), turns = 0; !hr && done < count; ++turns) {
        if (turns > f->sectors) hr = STG_E_CORRUPT;
        else hr = read_sectors(f, next, 1, (u8 *)difat);
        if (hr) break;
        to_words(difat, per);
        for (u32 i = 0; !hr && i < per - 1 && done < count; ++i)
            hr = read_sectors(f, difat[i], 1, (u8 *)f->fat + ((size_t)done++ << f->shift));
        next = difat[per - 1];
    }
    stg_free(difat);
    if (hr) return hr;
    f->fat_count = count * per;
    to_words(f->fat, f->fat_count);
    return 0;
}
static u32 load_minifat(StgFile *f, const u8 *header) {
    u32 count = get32(header + 64);
    if (!count) return 0;
    if (count > f->sectors) return STG_E_CORRUPT;
    f->minifat = stg_alloc((size_t)count << f->shift);
    if (!f->minifat) return STG_E_NOMEM;
    u32 hr = read_chain(f, get32(header + 60), (u8 *)f->minifat, (u64)count << f->shift);
    f->minifat_count = count << (f->shift - 2);
    to_words(f->minifat, f->minifat_count);
    return hr;
}
static u32 read_entry(StgFile *f, const u8 *e, StgNode **out) {
    u32 length = get16(e + 64) / 2, kind = e[66];
    u16 name[STG_NAME] = {0};
    if (kind != STG_STORAGE && kind != STG_STREAM && kind != STG_ROOT) return STG_E_CORRUPT;
    if (length > STG_NAME) return STG_E_CORRUPT;
    for (u32 i = 0; i + 1 < length; ++i) name[i] = (u16)get16(e + 2 * i);
    StgNode *n = stg_node((u8)kind, name);
    if (!n) return STG_E_NOMEM;
    __builtin_memcpy(n->clsid, e + 80, 16);
    n->state = get32(e + 96);
    n->created = get32(e + 100) | (u64)get32(e + 104) << 32;
    n->modified = get32(e + 108) | (u64)get32(e + 112) << 32;
    n->start = get32(e + 116);
    // Version 3 leaves the upper half of the size undefined.
    if (kind != STG_STORAGE) n->size = get32(e + 120) | (f->shift == 12 ? (u64)get32(e + 124) << 32 : 0);
    if (n->size > f->bytes) {
        stg_node_release(n);
        return STG_E_CORRUPT;
    }
    *out = n;
    return 0;
}
typedef struct { StgNode *node; u32 child, depth; } Pending;

// Walks the trees of siblings without recursion. An entry that is reached
// twice belongs to a damaged file.
static u32 read_children(StgFile *f, const u8 *entries, u32 count, StgNode *root, u32 child) {
    Pending *todo = stg_alloc(count * sizeof *todo);
    u32 *stack = stg_alloc(count * sizeof *stack), pending = 0;
    u8 *seen = stg_alloc(count);
    u32 hr = todo && stack && seen ? 0 : STG_E_NOMEM;
    if (!hr) {
        seen[0] = 1;
        todo[pending++] = (Pending){root, child, 0};
    }
    while (!hr && pending) {
        Pending p = todo[--pending];
        u32 depth = 0, at = p.child;
        // From the last to the first, because elements are added in front.
        while (!hr && (at != FREE_SECTOR || depth)) {
            if (at != FREE_SECTOR) {
                if (at >= count || seen[at]) hr = STG_E_CORRUPT;
                else {
                    seen[at] = 1;
                    stack[depth++] = at;
                    at = get32(entries + (size_t)at * ENTRY + 72);
                }
                continue;
            }
            const u8 *e = entries + (size_t)stack[--depth] * ENTRY;
            StgNode *n;
            if ((hr = read_entry(f, e, &n))) break;
            stg_append(p.node, n);
            if (n->kind == STG_ROOT || (n->kind == STG_STORAGE && p.depth >= STG_DEPTH)) hr = STG_E_CORRUPT;
            else if (n->kind == STG_STORAGE && get32(e + 76) != FREE_SECTOR)
                todo[pending++] = (Pending){n, get32(e + 76), p.depth + 1};
            at = get32(e + 68);
        }
    }
    stg_free(todo);
    stg_free(stack);
    stg_free(seen);
    return hr;
}
static u32 load_directory(StgFile *f, const u8 *header, StgNode **out) {
    u32 sectors, start = get32(header + 48);
    u32 hr = chain_length(f, start, &sectors);
    if (hr) return hr;
    if (!sectors || sectors > 0x7fffffffu >> f->shift) return STG_E_CORRUPT;
    u8 *entries = stg_alloc((size_t)sectors << f->shift);
    if (!entries) return STG_E_NOMEM;
    StgNode *root = NULL;
    hr = read_chain(f, start, entries, (u64)sectors << f->shift);
    if (!hr) hr = entries[66] == STG_ROOT ? read_entry(f, entries, &root) : STG_E_CORRUPT;
    if (!hr) {
        f->mini_start = root->start;
        f->mini_size = root->size;
        root->size = 0;
        hr = read_children(f, entries, sectors << (f->shift - 7), root, get32(entries + 76));
    }
    stg_free(entries);
    if (hr && root) stg_node_release(root);
    else *out = root;
    return hr;
}
void stg_file_close(StgFile *f) {
    stg_free(f->fat);
    stg_free(f->minifat);
    stg_free(f->mini);
    *f = (StgFile){0};
}
u32 stg_file_open(StgFile *f, StgStore *store, StgNode **root) {
    u8 *header = stg_alloc(512);
    u32 done = 0;
    *f = (StgFile){.store = store};
    *root = NULL;
    if (!header) return STG_E_NOMEM;
    u32 hr = store->read(store, 0, header, 512, &done);
    if (!(hr & 0x80000000u)) hr = done == 512 ? 0 : STG_E_HEADER;
    for (u32 i = 0; !hr && i < 8; ++i)
        if (header[i] != magic[i]) hr = STG_E_HEADER;
    u32 version = get16(header + 26);
    f->shift = get16(header + 30);
    if (!hr && (get16(header + 28) != 0xfffe || get16(header + 32) != MINI_SHIFT ||
                get32(header + 56) != MINI_LIMIT || (f->shift != 9 && f->shift != 12) ||
                version != (f->shift == 9 ? 3 : 4)))
        hr = STG_E_HEADER;
    if (!hr) hr = store->size(store, &f->bytes);
    // A caller-supplied ILockBytes may be larger than the address space.
    // Keep sector and page rounding representable in a PE32 allocation.
    if (!hr && sizeof(size_t) == 4 && f->bytes > SIZE_MAX - 4095 - sizeof(StgBytes)) hr = STG_E_FULL;
    if (!hr) {
        u64 sectors = (f->bytes + ((u64)1 << f->shift) - 1) >> f->shift;
        f->sectors = sectors > MAX_SECTOR ? MAX_SECTOR : sectors ? (u32)sectors - 1 : 0;
        hr = load_fat(f, header);
    }
    if (!hr) hr = load_minifat(f, header);
    if (!hr) hr = load_directory(f, header, root);
    stg_free(header);
    if (hr) stg_file_close(f);
    return hr;
}
static u32 load_mini(StgFile *f) {
    if (f->mini) return 0;
    if (f->mini_size > f->bytes) return STG_E_CORRUPT;
    u8 *mini = stg_alloc((size_t)((f->mini_size + 4095) & ~(u64)4095) + 1);
    if (!mini) return STG_E_NOMEM;
    u32 hr = read_chain(f, f->mini_start, mini, f->mini_size);
    if (hr) stg_free(mini);
    else f->mini = mini;
    return hr;
}
u32 stg_load(StgFile *f, StgNode *n) {
    if (n->data || !n->size) return 0;
    size_t room = (size_t)((n->size + 4095) & ~(u64)4095);
    u32 hr = n->size < MINI_LIMIT ? load_mini(f) : 0;
    StgBytes *b = hr ? NULL : stg_alloc(sizeof *b + room);
    if (!b) return hr ? hr : STG_E_NOMEM;
    b->refs = 1;
    b->room = room;
    if (n->size >= MINI_LIMIT) hr = read_chain(f, n->start, b->bytes, n->size);
    else {
        u32 sector = n->start;
        for (u32 at = 0; !hr && at < n->size; at += 1u << MINI_SHIFT) {
            if (sector >= f->minifat_count || ((u64)sector + 1) << MINI_SHIFT > ((f->mini_size + 63) & ~(u64)63)) hr = STG_E_CORRUPT;
            else {
                __builtin_memcpy(b->bytes + at, f->mini + ((size_t)sector << MINI_SHIFT), 1u << MINI_SHIFT);
                sector = f->minifat[sector];
            }
        }
    }
    if (hr) stg_free(b);
    else n->data = b;
    return hr;
}
u32 stg_load_all(StgFile *f, StgNode *n) {
    for (StgNode *c = n->children; c; c = c->next) {
        u32 hr = c->kind == STG_STREAM ? stg_load(f, c) : stg_load_all(f, c);
        if (hr) return hr;
    }
    return 0;
}

// Writing: streams, the mini stream, its table, the directory, then the
// allocation table with its index. The length is known before the first write.
typedef struct {
    StgStore *store;
    u32 shift, count, *fat, fat_room, next, minis, *minifat;
    StgNode **nodes;
    u32 *starts, *tree; // tree: left, right, child for each entry
    u8 *red, *sector;
} Writer;

static u32 count_nodes(StgNode *n) {
    u32 count = 1;
    for (StgNode *c = n->children; c; c = c->next) count += count_nodes(c);
    return count;
}
// Neighbours in the sorted list form a balanced tree. Only its last, incomplete
// level is red, so every path has the same number of black entries.
static u32 balance(Writer *w, u32 first, u32 count, u32 level) {
    if (!count) return FREE_SECTOR;
    u32 left = count / 2, id = first + left;
    w->red[id] = !level;
    w->tree[3 * id] = balance(w, first, left, level - 1);
    w->tree[3 * id + 1] = balance(w, id + 1, count - left - 1, level - 1);
    return id;
}
static void number_nodes(Writer *w, StgNode *root) {
    w->nodes[0] = root;
    w->count = 1;
    w->tree[0] = w->tree[1] = FREE_SECTOR;
    for (u32 at = 0; at < w->count; ++at) {
        u32 first = w->count, n = 0, level = 0;
        for (StgNode *c = w->nodes[at]->children; c; c = c->next, ++n) w->nodes[w->count++] = c;
        while ((n + 1) >> (level + 1)) ++level;
        // A complete tree has no red level.
        w->tree[3 * at + 2] = balance(w, first, n, (n + 1) & n ? level : level + 1);
    }
}
static u32 sectors_of(Writer *w, u64 bytes) { return (u32)((bytes + ((u64)1 << w->shift) - 1) >> w->shift); }
static u32 chain(Writer *w, u32 count) {
    u32 first = count ? w->next : END_OF_CHAIN;
    for (u32 i = 0; i < count; ++i, ++w->next) w->fat[w->next] = i + 1 < count ? w->next + 1 : END_OF_CHAIN;
    return first;
}
static u32 put(Writer *w, u32 sector, const void *data, u64 bytes) {
    u64 at = ((u64)sector + 1) << w->shift;
    const u8 *p = data;
    u32 hr = 0;
    while (!hr && bytes >> w->shift) {
        u32 n = bytes > 1u << 20 ? 1u << 20 : (u32)(bytes >> w->shift << w->shift);
        hr = w->store->write(w->store, at, p, n);
        at += n;
        p += n;
        bytes -= n;
    }
    if (hr || !bytes) return hr;
    __builtin_memset(w->sector, 0, (size_t)1 << w->shift);
    __builtin_memcpy(w->sector, p, (size_t)bytes);
    return w->store->write(w->store, at, w->sector, 1u << w->shift);
}
static u32 put_words(Writer *w, u32 sector, u32 *words, u32 count) {
    for (u32 i = 0; i < count; ++i) put32((u8 *)(words + i), words[i]);
    return put(w, sector, words, (u64)count * 4);
}
static void write_entry(Writer *w, u32 id, u8 *e, u32 mini_start) {
    StgNode *n = w->nodes[id];
    static const u16 root_name[] = u"Root Entry";
    const u16 *name = id ? n->name : root_name;
    u32 length = 0;
    for (; name[length]; ++length) put16(e + 2 * length, name[length]);
    put16(e + 64, 2 * (length + 1));
    e[66] = id ? n->kind : STG_ROOT;
    e[67] = !w->red[id];
    put32(e + 68, w->tree[3 * id]);
    put32(e + 72, w->tree[3 * id + 1]);
    put32(e + 76, w->tree[3 * id + 2]);
    if (n->kind != STG_STREAM) {
        __builtin_memcpy(e + 80, n->clsid, 16);
        put32(e + 96, n->state);
        if (id) put64(e + 100, n->created);
        put64(e + 108, n->modified);
    }
    put32(e + 116, !id ? mini_start : n->kind == STG_STREAM ? w->starts[id] : 0);
    put64(e + 120, !id ? (u64)w->minis << MINI_SHIFT : n->kind == STG_STREAM ? n->size : 0);
}
static u32 write_body(Writer *w) {
    u32 hr = 0, per = 1u << (w->shift - 2), size = 1u << w->shift;
    for (u32 i = 1; i < w->count; ++i) {
        StgNode *n = w->nodes[i];
        w->starts[i] = END_OF_CHAIN;
        if (n->kind != STG_STREAM || !n->size) continue;
        if (n->size >= MINI_LIMIT) w->starts[i] = chain(w, sectors_of(w, n->size));
        else {
            u32 count = (u32)(n->size + 63) >> MINI_SHIFT;
            w->starts[i] = w->minis;
            for (u32 k = 0; k < count; ++k, ++w->minis) w->minifat[w->minis] = k + 1 < count ? w->minis + 1 : END_OF_CHAIN;
        }
    }
    u32 mini_start = chain(w, sectors_of(w, (u64)w->minis << MINI_SHIFT));
    u32 table = sectors_of(w, (u64)w->minis * 4), table_start = chain(w, table);
    u32 folders = sectors_of(w, (u64)w->count * ENTRY), folder_start = chain(w, folders);
    // The table and its index describe themselves too.
    u32 fats = 0, difs = 0;
    for (;;) {
        u32 total = w->next + fats + difs, need = (u32)(((u64)total + per - 1) / per);
        if (need <= fats) break;
        fats = need;
        difs = need > 109 ? (need - 109 + per - 2) / (per - 1) : 0;
    }
    u32 fat_start = w->next;
    for (u32 i = 0; i < fats; ++i) w->fat[w->next++] = FAT_SECTOR;
    u32 dif_start = w->next;
    for (u32 i = 0; i < difs; ++i) w->fat[w->next++] = DIF_SECTOR;
    for (u32 i = w->next; i < fats * per; ++i) w->fat[i] = FREE_SECTOR;
    // Room first: a full disk must not cost the previous contents.
    u64 old = 0, bytes = ((u64)w->next + 1) << w->shift;
    hr = w->store->size(w->store, &old);
    if (!hr && bytes > old) hr = w->store->resize(w->store, bytes);

    for (u32 i = 1; !hr && i < w->count; ++i) {
        StgNode *n = w->nodes[i];
        if (n->kind == STG_STREAM && n->size >= MINI_LIMIT) hr = put(w, w->starts[i], n->data->bytes, n->size);
    }
    if (!hr && w->minis) {
        u8 *mini = stg_alloc((size_t)w->minis << MINI_SHIFT);
        if (!mini) return STG_E_NOMEM;
        for (u32 i = 1; i < w->count; ++i) {
            StgNode *n = w->nodes[i];
            if (n->kind == STG_STREAM && n->size && n->size < MINI_LIMIT)
                __builtin_memcpy(mini + ((size_t)w->starts[i] << MINI_SHIFT), n->data->bytes, (size_t)n->size);
        }
        hr = put(w, mini_start, mini, (u64)w->minis << MINI_SHIFT);
        stg_free(mini);
        for (u32 i = w->minis; i < table * per; ++i) w->minifat[i] = FREE_SECTOR;
        if (!hr) hr = put_words(w, table_start, w->minifat, table * per);
    }
    if (!hr) {
        u8 *entries = stg_alloc((size_t)folders << w->shift);
        if (!entries) return STG_E_NOMEM;
        for (u32 i = 0; i < folders << (w->shift - 7); ++i) {
            u8 *e = entries + (size_t)i * ENTRY;
            if (i < w->count) write_entry(w, i, e, mini_start);
            else for (u32 k = 68; k < 80; k += 4) put32(e + k, FREE_SECTOR);
        }
        hr = put(w, folder_start, entries, (u64)folders << w->shift);
        stg_free(entries);
    }
    if (!hr) hr = put_words(w, fat_start, w->fat, fats * per);
    for (u32 i = 0; !hr && i < difs; ++i) {
        u32 *index = w->minifat; // Large enough and no longer needed.
        for (u32 k = 0; k < per - 1; ++k) {
            u32 at = 109 + i * (per - 1) + k;
            index[k] = at < fats ? fat_start + at : FREE_SECTOR;
        }
        index[per - 1] = i + 1 < difs ? dif_start + i + 1 : END_OF_CHAIN;
        hr = put_words(w, dif_start + i, index, per);
    }
    if (hr) return hr;
    u8 *h = w->sector;
    __builtin_memset(h, 0, size);
    __builtin_memcpy(h, magic, 8);
    put16(h + 24, 0x3e);
    put16(h + 26, w->shift == 9 ? 3 : 4);
    put16(h + 28, 0xfffe);
    put16(h + 30, w->shift);
    put16(h + 32, MINI_SHIFT);
    if (w->shift == 12) put32(h + 40, folders);
    put32(h + 44, fats);
    put32(h + 48, folder_start);
    put32(h + 56, MINI_LIMIT);
    put32(h + 60, table_start);
    put32(h + 64, table);
    put32(h + 68, difs ? dif_start : END_OF_CHAIN);
    put32(h + 72, difs);
    for (u32 i = 0; i < 109; ++i) put32(h + 76 + 4 * i, i < fats ? fat_start + i : FREE_SECTOR);
    hr = w->store->write(w->store, 0, h, size);
    if (!hr && bytes < old) hr = w->store->resize(w->store, bytes);
    return hr ? hr : w->store->flush(w->store);
}
// All data must be loaded, because the old contents are written over.
u32 stg_file_write(StgStore *store, StgNode *root, u32 shift) {
    Writer w = {.store = store, .shift = shift};
    u32 count = count_nodes(root), per = 1u << (shift - 2);
    size_t minis = 0;
    u64 sectors = 0;
    w.nodes = stg_alloc(count * sizeof *w.nodes);
    w.starts = stg_alloc(count * sizeof *w.starts);
    w.tree = stg_alloc((size_t)count * 3 * sizeof *w.tree);
    w.red = stg_alloc(count);
    w.sector = stg_alloc((size_t)1 << shift);
    u32 hr = w.nodes && w.starts && w.tree && w.red && w.sector ? 0 : STG_E_NOMEM;
    if (!hr) {
        number_nodes(&w, root);
        for (u32 i = 1; i < count; ++i) {
            StgNode *n = w.nodes[i];
            if (n->kind != STG_STREAM) continue;
            if (n->size >= MINI_LIMIT) sectors += sectors_of(&w, n->size);
            else minis += (size_t)(n->size + 63) >> MINI_SHIFT;
        }
        sectors += sectors_of(&w, (u64)minis << MINI_SHIFT) + sectors_of(&w, (u64)minis * 4) + sectors_of(&w, (u64)count * ENTRY);
        if (sectors << shift > 0x7fc00000) hr = STG_E_FULL;
    }
    if (!hr) {
        sectors += sectors / 64 + 4 * per; // The table with its index, rounded up.
        w.fat = stg_alloc((size_t)sectors * 4);
        w.minifat = stg_alloc((minis + 2 * per) * 4);
        hr = w.fat && w.minifat ? write_body(&w) : STG_E_NOMEM;
    }
    stg_free(w.nodes);
    stg_free(w.starts);
    stg_free(w.tree);
    stg_free(w.red);
    stg_free(w.sector);
    stg_free(w.fat);
    stg_free(w.minifat);
    return hr;
}
