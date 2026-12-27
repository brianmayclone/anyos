// SPDX-License-Identifier: MIT
#include "pe_resources.h"

void *malloc(size_t);
void free(void *);
typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
enum { LIMIT = 0x7fff0000, SECTION = 40, DIRECTORY = 16, ENTRY = 8, LEAF = 16 };
enum { RESOURCE_DIR = 2, CERTIFICATE_DIR = 4, DEBUG_DIR = 6, BOUND_DIR = 11 };
#define TEXT_FLAG 0x80000000u

static u32 get16(const u8 *p) { return p[0] | (u32)p[1] << 8; }
static u32 get32(const u8 *p) { return get16(p) | get16(p + 2) << 16; }
static void put16(u8 *p, u32 v) { p[0] = (u8)v, p[1] = (u8)(v >> 8); }
static void put32(u8 *p, u32 v) { put16(p, v), put16(p + 2, v >> 16); }
static void copy(void *to, const void *from, size_t n) {
    u8 *a = to;
    const u8 *b = from;
    while (n--) *a++ = *b++;
}
static void clear(void *to, size_t n) {
    u8 *a = to;
    while (n--) *a++ = 0;
}
static u32 align(u32 value, u32 to) { return (value + to - 1) & ~(to - 1); }

// ---- The headers of a program
typedef struct {
    u32 pe, optional, directories, directory_count, table, sections, section_align, file_align;
} Image;

static int open_image(const u8 *f, size_t size, Image *im) {
    if (size < 64 || size > LIMIT || get16(f) != 0x5a4d) return 0;
    u32 pe = get32(f + 60);
    if (pe > size - 24 || size - 24 < 24 || get32(f + pe) != 0x4550) return 0;
    u32 length = get16(f + pe + 20), room = (u32)size - pe - 24;
    if (length > room || length < 96) return 0;
    u32 optional = pe + 24, magic = get16(f + optional), fixed = magic == 0x10b ? 96 : magic == 0x20b ? 112 : 0;
    if (!fixed || length < fixed) return 0;
    *im = (Image){pe, optional, optional + fixed, get32(f + optional + fixed - 4), optional + length,
                  get16(f + pe + 6), get32(f + optional + 32), get32(f + optional + 36)};
    if (im->directory_count > (length - fixed) / 8) return 0;
    if (!im->sections || im->sections > 96 || im->sections * SECTION > room - length) return 0;
    if (!im->section_align || (im->section_align & (im->section_align - 1)) || im->section_align > 0x1000000) return 0;
    if (!im->file_align || (im->file_align & (im->file_align - 1)) || im->file_align > 0x10000) return 0;
    for (u32 i = 0; i < im->sections; ++i) {
        const u8 *s = f + im->table + i * SECTION;
        if (get32(s + 8) > LIMIT || get32(s + 12) > LIMIT || get32(s + 16) > LIMIT || get32(s + 20) > LIMIT) return 0;
        if (get32(s + 8) + get32(s + 12) > LIMIT) return 0;
        if (get32(s + 16) && get32(s + 16) + get32(s + 20) > size) return 0;
    }
    return 1;
}
int wxe_resources_check(const uint8_t *file, size_t size) {
    Image im;
    return open_image(file, size, &im);
}
// The place in the file, with the number of bytes that follow in the section.
static const u8 *at_address(const u8 *f, const Image *im, u32 address, u32 *left) {
    for (u32 i = 0; i < im->sections; ++i) {
        const u8 *s = f + im->table + i * SECTION;
        u32 start = get32(s + 12), raw = get32(s + 16);
        if (address < start || address - start >= raw) continue;
        *left = raw - (address - start);
        return f + get32(s + 20) + (address - start);
    }
    return NULL;
}

// ---- The list
struct ResourceMemory {
    ResourceMemory *next;
    size_t used, size;
};
static void *take(ResourceList *l, size_t n) {
    n = (n + 7) & ~(size_t)7;
    ResourceMemory *m = l->memory;
    if (!m || m->size - m->used < n) {
        size_t size = n > 16000 ? n : 16000;
        m = malloc(sizeof *m + 8 + size);
        if (!m) return NULL;
        *m = (ResourceMemory){l->memory, 0, size};
        l->memory = m;
    }
    u8 *start = (u8 *)(((uintptr_t)(m + 1) + 7) & ~(uintptr_t)7) + m->used;
    m->used += n;
    return start;
}
void wxe_resources_free(ResourceList *l) {
    for (ResourceMemory *m = l->memory, *next; m; m = next) next = m->next, free(m);
    *l = (ResourceList){0};
}
// Texts come before numbers.
static int compare(ResourceKey a, ResourceKey b) {
    if (!a.text != !b.text) return a.text ? -1 : 1;
    if (a.text)
        for (u32 i = 0; i < a.value && i < b.value; ++i)
            if (a.text[i] != b.text[i]) return a.text[i] < b.text[i] ? -1 : 1;
    return a.value == b.value ? 0 : a.value < b.value ? -1 : 1;
}
static int order(const ResourceItem *i, ResourceKey type, ResourceKey name, u16 language) {
    int c = compare(i->type, type);
    if (!c) c = compare(i->name, name);
    return c ? c : (int)i->language - (int)language;
}
static int keep_key(ResourceList *l, ResourceKey *k) {
    if (!k->text) return 1;
    u16 *text = take(l, ((size_t)k->value + 1) * 2);
    if (!text) return 0;
    for (u32 i = 0; i < k->value; ++i) text[i] = k->text[i];
    k->text = text;
    return 1;
}
static ResourceItem *place(ResourceList *l, ResourceKey type, ResourceKey name, u16 language) {
    ResourceItem *before = NULL, *next = l->first;
    if (l->last && order(l->last, type, name, language) < 0) before = l->last, next = NULL;
    for (; next; before = next, next = next->next) {
        int c = order(next, type, name, language);
        if (!c) return next;
        if (c > 0) break;
    }
    ResourceItem *item = take(l, sizeof *item);
    if (!item || !keep_key(l, &type) || !keep_key(l, &name)) return NULL;
    *item = (ResourceItem){.next = next, .type = type, .name = name, .language = language};
    if (before) before->next = item;
    else l->first = item;
    if (!next) l->last = item;
    return item;
}
int wxe_resources_set(ResourceList *l, ResourceKey type, ResourceKey name, uint16_t language, const void *data, uint32_t size) {
    u8 *bytes = take(l, size);
    ResourceItem *item = bytes ? place(l, type, name, language) : NULL;
    if (!item) return RESOURCES_NO_MEMORY;
    copy(bytes, data, size);
    item->data = bytes, item->size = size, item->code_page = 0;
    return RESOURCES_DONE;
}
int wxe_resources_remove(ResourceList *l, ResourceKey type, ResourceKey name, uint16_t language) {
    for (ResourceItem *before = NULL, *i = l->first; i; before = i, i = i->next) {
        if (order(i, type, name, language)) continue;
        if (before) before->next = i->next;
        else l->first = i->next;
        if (l->last == i) l->last = before;
        return 1;
    }
    return 0;
}

// ---- Reading
typedef struct {
    const u8 *file, *root;
    const Image *image;
    ResourceList *list;
    u32 left, items;
} Reader;

static int read_key(const Reader *r, u32 value, ResourceKey *k, u16 *text) {
    *k = (ResourceKey){NULL, value};
    if (!(value & TEXT_FLAG)) return value <= 0xffff;
    value &= ~TEXT_FLAG;
    if (value > r->left || r->left - value < 2) return 0;
    u32 n = get16(r->root + value);
    if (n > 255 || n * 2 > r->left - value - 2) return 0;
    for (u32 i = 0; i < n; ++i) text[i] = (u16)get16(r->root + value + 2 + i * 2);
    *k = (ResourceKey){text, n};
    return 1;
}
static int read_level(Reader *r, u32 offset, int level, ResourceKey *path) {
    u16 text[256];
    if (offset > r->left || r->left - offset < DIRECTORY) return RESOURCES_BAD_IMAGE;
    const u8 *d = r->root + offset;
    u32 count = get16(d + 12) + get16(d + 14);
    if (count > (r->left - offset - DIRECTORY) / ENTRY) return RESOURCES_BAD_IMAGE;
    for (u32 i = 0; i < count; ++i) {
        const u8 *e = d + DIRECTORY + i * ENTRY;
        u32 next = get32(e + 4);
        if (!read_key(r, get32(e), &path[level], text) || !(next & TEXT_FLAG) != (level == 2)) return RESOURCES_BAD_IMAGE;
        if (level < 2) {
            int error = read_level(r, next & ~TEXT_FLAG, level + 1, path);
            if (error) return error;
            continue;
        }
        if (path[2].text || next > r->left || r->left - next < LEAF || ++r->items > 1000000) return RESOURCES_BAD_IMAGE;
        const u8 *leaf = r->root + next;
        u32 room = 0, size = get32(leaf + 4);
        const u8 *data = at_address(r->file, r->image, get32(leaf), &room);
        if (size && (!data || size > room)) return RESOURCES_BAD_IMAGE;
        ResourceItem *item = place(r->list, path[0], path[1], (u16)path[2].value);
        if (!item) return RESOURCES_NO_MEMORY;
        item->data = data, item->size = size, item->code_page = get32(leaf + 8);
    }
    return RESOURCES_DONE;
}
int wxe_resources_read(const uint8_t *file, size_t size, ResourceList *l) {
    Image im;
    if (!open_image(file, size, &im)) return RESOURCES_BAD_IMAGE;
    u32 address = im.directory_count > RESOURCE_DIR ? get32(file + im.directories + RESOURCE_DIR * 8) : 0;
    if (!address) return RESOURCES_DONE;
    Reader r = {.file = file, .image = &im, .list = l};
    r.root = at_address(file, &im, address, &r.left);
    if (!r.root) return RESOURCES_BAD_IMAGE;
    ResourceKey path[3];
    return read_level(&r, 0, 0, path);
}

// ---- Writing
// Directories by level, then the leaves, the texts and the data.
typedef struct { u32 types, names, leaves, texts, data, size; } Layout;

static int measure(const ResourceList *l, Layout *out) {
    uint64_t types = 0, names = 0, items = 0, texts = 0, data = 0;
    for (const ResourceItem *i = l->first, *before = NULL; i; before = i, i = i->next) {
        int type = !before || compare(before->type, i->type), name = type || compare(before->name, i->name);
        types += type, names += name, ++items;
        if (type && i->type.text) texts += 2 + i->type.value * 2;
        if (name && i->name.text) texts += 2 + i->name.value * 2;
        data += ((uint64_t)i->size + 7) & ~(uint64_t)7;
    }
    uint64_t at = DIRECTORY + types * ENTRY;
    uint64_t names_at = at + types * DIRECTORY + names * ENTRY, leaves = names_at + names * DIRECTORY + items * ENTRY;
    uint64_t texts_at = leaves + items * LEAF, data_at = (texts_at + texts + 7) & ~(uint64_t)7;
    if (data_at + data > LIMIT / 2) return 0;
    *out = (Layout){(u32)at, (u32)names_at, (u32)leaves, (u32)texts_at, (u32)data_at, (u32)(data_at + data)};
    return 1;
}
static u32 add_entry(u8 *base, u32 directory, ResourceKey key, u32 target, u32 *texts) {
    u8 *d = base + directory;
    u32 named = get16(d + 12), numbered = get16(d + 14);
    u8 *e = d + DIRECTORY + (named + numbered) * ENTRY;
    if (key.text) {
        put32(e, *texts | TEXT_FLAG);
        put16(base + *texts, key.value);
        for (u32 i = 0; i < key.value; ++i) put16(base + *texts + 2 + i * 2, key.text[i]);
        *texts += 2 + key.value * 2;
        put16(d + 12, named + 1);
    } else {
        put32(e, key.value);
        put16(d + 14, numbered + 1);
    }
    put32(e + 4, target);
    return (u32)(e + ENTRY - base);
}
static void fill(const ResourceList *l, Layout at, u8 *base, u32 address) {
    u32 type_dir = 0, name_dir = 0;
    for (const ResourceItem *i = l->first, *before = NULL; i; before = i, i = i->next) {
        int type = !before || compare(before->type, i->type), name = type || compare(before->name, i->name);
        if (type) {
            type_dir = at.types;
            add_entry(base, 0, i->type, type_dir | TEXT_FLAG, &at.texts);
            at.types += DIRECTORY;
        }
        if (name) {
            name_dir = at.names;
            at.types = add_entry(base, type_dir, i->name, name_dir | TEXT_FLAG, &at.texts);
            at.names += DIRECTORY;
        }
        at.names = add_entry(base, name_dir, (ResourceKey){NULL, i->language}, at.leaves, &at.texts);
        put32(base + at.leaves, address + at.data);
        put32(base + at.leaves + 4, i->size);
        put32(base + at.leaves + 8, i->code_page);
        at.leaves += LEAF;
        copy(base + at.data, i->data, i->size);
        at.data += (i->size + 7) & ~7u;
    }
}
static void write_checksum(u8 *f, size_t size, u8 *field) {
    u32 sum = 0;
    put32(field, 0);
    for (size_t i = 0; i < size; i += 2) {
        sum += i + 1 < size ? get16(f + i) : f[i];
        sum = (sum & 0xffff) + (sum >> 16);
    }
    put32(field, sum + (u32)size);
}
static int same_name(const u8 *section, const char *name) {
    for (int i = 0; i < 8; ++i) {
        if (section[i] != (u8)*name) return 0;
        if (*name) ++name;
    }
    return 1;
}

// Where the resources go: old bytes [start, end) of the file make room for
// new ones, and sections above `address` move by `shift`.
typedef struct { int section, added; u32 address, room, shift, start, end; } Plan;

static int plan_section(const u8 *f, size_t size, const Image *im, u32 needed, Plan *p) {
    u32 address = get32(f + im->directories + RESOURCE_DIR * 8), top = 0, raw_end = 0, first_raw = (u32)size;
    int own = -1;
    for (u32 i = 0; i < im->sections; ++i) {
        const u8 *s = f + im->table + i * SECTION;
        u32 start = get32(s + 12), length = get32(s + 8) ? get32(s + 8) : get32(s + 16), raw = get32(s + 16), at = get32(s + 20);
        if (start + length > top) top = start + length;
        if (raw && at + raw > raw_end) raw_end = at + raw;
        if (raw && at < first_raw) first_raw = at;
        if (address && start == address && raw && at && same_name(s, ".rsrc")) own = (int)i;
    }
    if (own >= 0) {
        const u8 *s = f + im->table + (u32)own * SECTION;
        u32 next = 0, end = get32(s + 20) + get32(s + 16);
        for (u32 i = 0; i < im->sections; ++i) // keeps the sections behind it aligned
            if (get32(f + im->table + i * SECTION + 16) && get32(f + im->table + i * SECTION + 20) >= align(end, im->file_align)) {
                end = align(end, im->file_align);
                break;
            }
        int movable = 1; // Only relocations can move, nothing else in the program points to them.
        for (u32 i = 0; i < im->sections; ++i) {
            const u8 *other = f + im->table + i * SECTION;
            u32 start = get32(other + 12);
            if (start <= address) continue;
            if (!next || start < next) next = start;
            if (!same_name(other, ".reloc")) movable = 0;
        }
        u32 wanted = align(needed, im->section_align), room = next ? next - address : wanted;
        *p = (Plan){own, 0, address, needed, 0, get32(s + 20), end};
        if (wanted == room) return RESOURCES_DONE;
        if (movable) {
            p->shift = wanted - room;
            return RESOURCES_DONE;
        }
        p->room = room;
        if (wanted < room) return RESOURCES_DONE;
    }
    // A section of its own at the end, before data that belongs to no section.
    u32 header_end = im->table + (im->sections + 1) * SECTION;
    if (im->sections >= 96 || header_end > first_raw || header_end > get32(f + im->optional + 60)) return RESOURCES_NO_ROOM;
    if (!raw_end) raw_end = align(get32(f + im->optional + 60), im->file_align);
    if (raw_end > size) return RESOURCES_BAD_IMAGE;
    *p = (Plan){(int)im->sections, 1, align(top, im->section_align), needed, 0, raw_end, raw_end};
    return RESOURCES_DONE;
}

int wxe_resources_write(const uint8_t *file, size_t size, const ResourceList *l, uint8_t **out, size_t *out_size) {
    Image im;
    Layout layout;
    Plan p;
    *out = NULL;
    if (!open_image(file, size, &im) || im.directory_count <= RESOURCE_DIR) return RESOURCES_BAD_IMAGE;
    if (!measure(l, &layout)) return RESOURCES_NO_ROOM;
    int error = plan_section(file, size, &im, layout.size, &p);
    if (error) return error;
    // Both the start and the size of the section are multiples of the alignment.
    u32 start = p.added ? align(p.start, im.file_align) : p.start, raw = align(layout.size, im.file_align);
    u32 tail = align(start + raw, im.file_align), moved = tail - p.end;
    uint64_t total = (uint64_t)tail + (size - p.end);
    if (total > LIMIT) return RESOURCES_NO_ROOM;
    u8 *f = malloc((size_t)total);
    if (!f) return RESOURCES_NO_MEMORY;
    copy(f, file, p.start);
    clear(f + p.start, tail - p.start);
    copy(f + tail, file + p.end, size - p.end);
    fill(l, layout, f + start, p.address);

    // Places in the file behind the section, and addresses of moved sections.
    u32 old_debug = im.directory_count > DEBUG_DIR ? get32(file + im.directories + DEBUG_DIR * 8) : 0, left = 0;
    u32 debug_size = old_debug ? get32(file + im.directories + DEBUG_DIR * 8 + 4) : 0;
    const u8 *debug = old_debug ? at_address(file, &im, old_debug, &left) : NULL;
    if (debug && debug_size <= left && (size_t)(debug - file) < p.start)
        for (u32 i = 0; i + 28 <= debug_size; i += 28) {
            u8 *place = f + (debug - file) + i + 24;
            if (get32(place) >= p.end) put32(place, get32(place) + moved);
        }
    if (get32(f + im.pe + 12) >= p.end) put32(f + im.pe + 12, get32(f + im.pe + 12) + moved); // symbols
    for (u32 i = 0; i < im.directory_count && i < 16; ++i) {
        u8 *d = f + im.directories + i * 8;
        u32 value = get32(d);
        if (i == CERTIFICATE_DIR ? value >= p.end : value > p.address && p.shift) put32(d, value + (i == CERTIFICATE_DIR ? moved : p.shift));
    }
    u32 top = 0, old_raw = 0;
    if (p.added) {
        // Bound imports lie behind the table of sections. They only save time.
        if (im.directory_count > BOUND_DIR) clear(f + im.directories + BOUND_DIR * 8, 8);
        u8 *s = f + im.table + im.sections * SECTION;
        clear(s, SECTION);
        copy(s, ".rsrc", 5);
        put32(s + 12, p.address);
        put32(s + 36, 0x40000040); // initialized data, readable
        put16(f + im.pe + 6, im.sections + 1);
    }
    for (u32 i = 0; i < im.sections + (u32)p.added; ++i) {
        u8 *s = f + im.table + i * SECTION;
        if ((int)i == p.section) {
            old_raw = get32(s + 16);
            put32(s + 8, p.room);
            put32(s + 16, raw);
            put32(s + 20, start);
        } else {
            if (get32(s + 12) > p.address) put32(s + 12, get32(s + 12) + p.shift);
            if (get32(s + 16) && get32(s + 20) >= p.end) put32(s + 20, get32(s + 20) + moved);
        }
        u32 end = get32(s + 12) + (get32(s + 8) ? get32(s + 8) : get32(s + 16));
        if (end > top) top = end;
    }
    put32(f + im.directories + RESOURCE_DIR * 8, p.address);
    put32(f + im.directories + RESOURCE_DIR * 8 + 4, layout.size);
    put32(f + im.optional + 8, get32(f + im.optional + 8) + raw - old_raw);
    put32(f + im.optional + 56, align(top, im.section_align));
    if (get32(f + im.optional + 64)) write_checksum(f, (size_t)total, f + im.optional + 64);
    *out = f;
    *out_size = (size_t)total;
    return RESOURCES_DONE;
}
