// SPDX-License-Identifier: MIT
// Registry files ("regf"), subtree copies and renames. Keys are directories
// and values are files, so everything below works on encoded paths. Names
// keep their encoding wherever the subtree goes.
#pragma once

enum { NOT_PRIVILEGED = 1314, BAD_HIVE = 1009, HIVE_LIMIT = 256 * 1024 * 1024, SEGMENT = 16344 };

static unsigned path_units(const Unit *path) {
    unsigned n = 0;
    while (path[n]) ++n;
    return n;
}

static uint32_t get32(const uint8_t *p) {
    return p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24;
}
static unsigned get16(const uint8_t *p) { return p[0] | p[1] << 8; }
static void move_bytes(void *to, const void *from, size_t n) {
    __asm__ volatile("rep movsb" : "+D"(to), "+S"(from), "+c"(n) : : "memory");
}

// A new value needs no temporary file: nobody can hold an earlier version.
static int create_value(const Unit *path, const void *record, unsigned bytes, unsigned mode) {
    if (stored(path)) {
        if (key_put(path, record, bytes, NULL, 0, mode == 1)) return 0;
        unsigned error = GetLastError();
        return error == EXISTS ? 80 : error ? (int)error : DENIED;
    }
    Handle f = CreateFileW(path, 0x40000000u, 0, NULL, mode, 0, 0);
    if (f == (Handle)-1) {
        unsigned error = GetLastError();
        return error ? (int)error : DENIED;
    }
    unsigned wrote = 0;
    int ok = WriteFile(f, record, bytes, &wrote, NULL) && wrote == bytes;
    if (!CloseHandle(f)) ok = 0;
    return ok ? 0 : 29; // ERROR_WRITE_FAULT
}

static int read_all(const Unit *path, unsigned limit, uint8_t **out, unsigned *bytes) {
    if (stored(path)) {
        *out = NULL;
        for (unsigned room = 0;;) {
            if (!key_get(path, 0, *out, room, bytes)) {
                int err = (int)GetLastError();
                if (*out) HeapFree(GetProcessHeap(), 0, *out);
                return err;
            }
            if (*out && *bytes <= room) return 0;
            if (*bytes > limit) {
                if (*out) HeapFree(GetProcessHeap(), 0, *out);
                return CORRUPT;
            }
            if (*out) HeapFree(GetProcessHeap(), 0, *out);
            room = *bytes;
            if (!(*out = HeapAlloc(GetProcessHeap(), 0, room + 1))) return 8;
        }
    }
    Handle f = CreateFileW(path, 0x80000000u, 7, NULL, 3, 0, 0);
    if (f == (Handle)-1) return (int)GetLastError();
    uint64_t size = 0;
    int err = 0;
    unsigned got = 0;
    *out = NULL;
    if (!GetFileSizeEx(f, &size) || size > limit) err = CORRUPT;
    else if (!(*out = HeapAlloc(GetProcessHeap(), 0, (size_t)size + 1))) err = 8;
    for (unsigned at = 0; !err && at < size; at += got)
        if (!ReadFile(f, *out + at, (unsigned)size - at, &got, NULL) || !got) err = CORRUPT;
    CloseHandle(f);
    if (err && *out) HeapFree(GetProcessHeap(), 0, *out);
    if (!err) *bytes = (unsigned)size;
    return err;
}

// Names of one kind below a key, collected in a single pass so that no
// directory search stays open while the caller descends.
typedef struct {
    uint8_t *data; // records: unsigned units, shadow; Unit name[units + 1], padded
    unsigned used, capacity, count;
    const Selection *pick;
} Names;
static int collect(void *context, const Unit *name, unsigned units) {
    Names *list = context;
    unsigned bytes = (8 + 2 * (units + 1) + 3) & ~3u;
    if (bytes > list->capacity - list->used) {
        unsigned capacity = list->capacity ? 2 * list->capacity : 4096;
        uint8_t *grown = HeapAlloc(GetProcessHeap(), 0, capacity);
        if (!grown) return 8;
        copy(grown, list->data, list->used);
        if (list->data) HeapFree(GetProcessHeap(), 0, list->data);
        list->data = grown;
        list->capacity = capacity;
    }
    unsigned head[2] = {units, (unsigned)list->pick->shadow};
    copy(list->data + list->used, head, 8);
    copy(list->data + list->used + 8, name, 2 * (units + 1));
    list->used += bytes;
    ++list->count;
    return 0;
}
static void drop_names(Names *list) {
    if (list->data) HeapFree(GetProcessHeap(), 0, list->data);
    list->data = NULL;
}
static __attribute__((noinline)) int gather(const Key *key, int directory, int shadow, Names *list) {
    Selection pick;
    pick.index = 0;
    pick.directory = directory;
    pick.found = 0;
    *list = (Names){.pick = &pick};
    Inventory inv = {.visit = collect, .context = list};
    int err = shadow ? inventory(key, &inv, &pick) : scan(key, &inv, &pick, 0);
    if (err) drop_names(list);
    return err;
}
static const Unit *record_name(const Names *list, unsigned at) {
    return (const Unit *)(list->data + at + 8);
}
static unsigned next_record(const Names *list, unsigned at) {
    return at + ((8 + 2 * (get32(list->data + at) + 1) + 3) & ~3u);
}

// Restoring and saving a hive needs a privilege in Windows, not key access.
static int privileged_key(Handle h, Key *key) {
    unsigned uid;
    if (!principal(&uid) || !administrator(uid)) return NOT_PRIVILEGED;
    int err = resolve(h, key, ACCESS_QUERY);
    if (!err && (!key->path[0] || key->system || key->package)) err = DENIED;
    return err;
}

// ---- Reading a hive. Offsets come from the file: check every cell.
typedef struct {
    const uint8_t *bins;
    unsigned length, budget, minor;
    int write;
    Unit label[260];
} HiveReader;

static const uint8_t *cell(HiveReader *h, unsigned at, unsigned need) {
    if (!h->budget || (at & 7) || at > h->length - 8) return NULL;
    --h->budget;
    unsigned size = 0u - get32(h->bins + at); // allocated cells are negative
    if (size > h->length - at || size < 4 || size - 4 < need) return NULL;
    return h->bins + at + 4;
}

static int hive_label(HiveReader *h, const uint8_t *p, unsigned bytes, int compact, int value) {
    unsigned n = compact ? bytes : bytes / 2;
    if (n >= 260 || (!compact && (bytes & 1)) || (!n && !value)) return 0;
    for (unsigned i = 0; i < n; ++i) {
        Unit c = compact ? p[i] : (Unit)get16(p + 2 * i);
        if (!c || (c == '\\' && !value)) return 0;
        h->label[i] = c;
    }
    h->label[n] = 0;
    return 1;
}

static __attribute__((noinline)) int restore_value(HiveReader *h, Key *key, unsigned end, unsigned at) {
    const uint8_t *v = cell(h, at, 20);
    if (!v || get16(v) != 0x6b76 || !cell(h, at, 20 + get16(v + 2)) ||
        !hive_label(h, v + 20, get16(v + 2), get16(v + 16) & 1, 1)) return BAD_HIVE;
    const Unit *name = h->label;
    unsigned n = end, size = get32(v + 4) & 0x7fffffff, type = get32(v + 12);
    int err = component(key->path, &n, &name, 1);
    if (err) return err;
    if (size > LIMIT) return TOO_LONG;
    const uint8_t *data = v + 8, *list = NULL;
    unsigned parts = 0;
    if (get32(v + 4) & 0x80000000u) {
        if (size > 4) return BAD_HIVE;
    } else if (size > SEGMENT && h->minor > 3) {
        const uint8_t *big = cell(h, get32(v + 8), 8);
        parts = (size + SEGMENT - 1) / SEGMENT;
        if (!big || get16(big) != 0x6264 || get16(big + 2) != parts ||
            !(list = cell(h, get32(big + 4), 4 * parts))) return BAD_HIVE;
    } else if (size && !(data = cell(h, get32(v + 8), size))) return BAD_HIVE;
    uint8_t local[260], *record = local;
    if (size + 4 > sizeof local && !(record = HeapAlloc(GetProcessHeap(), 0, size + 4))) return 8;
    copy(record, &type, 4);
    if (parts) {
        for (unsigned i = 0; !err && i < parts; ++i) {
            unsigned part = i + 1 < parts ? SEGMENT : size - i * SEGMENT;
            const uint8_t *p = cell(h, get32(list + 4 * i), part);
            if (p) copy(record + 4 + i * SEGMENT, p, part);
            else err = BAD_HIVE;
        }
    } else copy(record + 4, data, size);
    if (!err && h->write) {
        spell(key->path + end + 2, h->label);
        err = create_value(key->path, record, size + 4, 2);
        unspell(key->path + end + 2);
    }
    if (record != local) HeapFree(GetProcessHeap(), 0, record);
    return err;
}

static int restore_key(HiveReader *, Key *, unsigned, unsigned, int);
static int restore_list(HiveReader *h, Key *key, unsigned end, unsigned at, unsigned level) {
    const uint8_t *p = cell(h, at, 4);
    if (!p) return BAD_HIVE;
    unsigned kind = get16(p), count = get16(p + 2);
    unsigned stride = kind == 0x666c || kind == 0x686c ? 8 : 4; // lf, lh
    if ((stride == 4 && kind != 0x696c && (kind != 0x6972 || level)) || // li, ri
        !cell(h, at, 4 + stride * count)) return BAD_HIVE;
    for (unsigned i = 0; i < count; ++i) {
        unsigned child = get32(p + 4 + stride * i);
        int err = kind == 0x6972 ? restore_list(h, key, end, child, 1) : restore_key(h, key, end, child, 0);
        if (err) return err;
    }
    return 0;
}

static int restore_key(HiveReader *h, Key *key, unsigned end, unsigned at, int root) {
    const uint8_t *nk = cell(h, at, 76);
    if (!nk || get16(nk) != 0x6b6e) return BAD_HIVE;
    int err = 0;
    // The caller's key takes the place of the root and keeps its name.
    if (!root) {
        if (!cell(h, at, 76 + get16(nk + 72)) ||
            !hive_label(h, nk + 76, get16(nk + 72), get16(nk + 2) & 0x20, 0)) return BAD_HIVE;
        const Unit *name = h->label;
        unsigned part = end + 2;
        err = component(key->path, &end, &name, 0);
        if (!err && h->write) {
            spell(key->path + part, h->label);
            err = directory(key->path);
            unspell(key->path + part);
        }
    }
    unsigned values = get32(nk + 36);
    if (!err && values) {
        const uint8_t *list = values < 0x1000000 ? cell(h, get32(nk + 40), 4 * values) : NULL;
        if (!list) return BAD_HIVE;
        for (unsigned i = 0; !err && i < values; ++i) {
            err = restore_value(h, key, end, get32(list + 4 * i));
            key->path[end] = 0;
        }
    }
    if (!err && get32(nk + 20)) {
        unsigned below = end;
        err = restore_list(h, key, below, get32(nk + 28), 0);
        key->path[end] = 0;
    }
    return err;
}

// Replace the contents of a key by those of a file.
static int load_hive(Key *key, const Unit *file) {
    uint8_t *data;
    unsigned bytes = 0, sum = 0;
    int err = read_all(file, HIVE_LIMIT, &data, &bytes);
    if (err) return err == CORRUPT ? BAD_HIVE : err;
    err = 1017; // ERROR_NOT_REGISTRY_FILE
    if (bytes >= 8192 && get32(data) == 0x66676572) {
        for (unsigned i = 0; i < 508; i += 4) sum ^= get32(data + i);
        unsigned length = get32(data + 40);
        if (sum == get32(data + 508) && get32(data + 20) == 1 && length >= 4096 && length <= bytes - 4096) {
            HiveReader reader = {.bins = data + 4096, .length = length, .minor = get32(data + 24)};
            unsigned end = path_units(key->path), root = get32(data + 36);
            // Check everything, including the path lengths, before the old
            // contents go. A damaged file must leave the key as it was.
            reader.budget = length;
            err = restore_key(&reader, key, end, root, 1);
            key->path[end] = 0;
            if (!err) err = remove_contents(key, 1, 1, 1);
            if (!err) {
                reader.write = 1;
                reader.budget = length;
                err = restore_key(&reader, key, end, root, 1);
                key->path[end] = 0;
                close_cursors(0, key->path, 1);
                changed(key->path, 5);
            }
        }
    }
    HeapFree(GetProcessHeap(), 0, data);
    return err;
}

long API(RegRestoreKeyW, 12) RegRestoreKeyW(Handle h, const Unit *file, unsigned flags) {
    if (!file || !*file) return INVALID;
    if (flags & ~8u) return UNSUPPORTED; // only REG_FORCE_RESTORE
    Key key;
    int err = privileged_key(h, &key);
    return err ? err : load_hive(&key, file);
}

// ---- Writing a hive in the 1.3 format, which every Windows version reads.
typedef struct {
    uint8_t *data;
    unsigned used, capacity, limit, keys, security;
    Unit scratch[260];
} HiveWriter;
static void put32(HiveWriter *w, unsigned at, uint32_t v) { copy(w->data + at, &v, 4); }
static void put16(HiveWriter *w, unsigned at, uint16_t v) { copy(w->data + at, &v, 2); }

// Returns the position of zeroed cell contents, or 0 when out of memory.
// Hive offsets are relative to the bins, which start at 4096.
static unsigned new_cell(HiveWriter *w, unsigned need) {
    unsigned size = (need + 4 + 7) & ~7u;
    if (size > w->limit - w->used) {
        unsigned rest = w->limit - w->used, bin = (size + 32 + 4095) & ~4095u, start = w->limit;
        if (rest) put32(w, w->used, rest);
        if (bin > HIVE_LIMIT - start) return 0;
        if (start + bin > w->capacity) {
            unsigned capacity = w->capacity ? w->capacity : 65536;
            while (capacity < start + bin) capacity *= 2;
            uint8_t *grown = HeapAlloc(GetProcessHeap(), 8, capacity); // zeroed
            if (!grown) return 0;
            if (w->data) {
                move_bytes(grown, w->data, start);
                HeapFree(GetProcessHeap(), 0, w->data);
            }
            w->data = grown;
            w->capacity = capacity;
        }
        w->limit = start + bin;
        put32(w, start, 0x6e696268); // hbin
        put32(w, start + 4, start - 4096);
        put32(w, start + 8, bin);
        w->used = start + 32;
    }
    unsigned at = w->used;
    put32(w, at, 0u - size);
    w->used += size;
    return at + 4;
}
static uint32_t hive_offset(unsigned at) { return at - 4 - 4096; }

static unsigned put_name(uint8_t *to, const Unit *name, unsigned units, int compact) {
    if (!compact) {
        copy(to, name, 2 * units);
        return 2 * units;
    }
    for (unsigned i = 0; i < units; ++i) to[i] = (uint8_t)name[i];
    return units;
}
static int is_compact(const Unit *name) {
    while (*name)
        if (*name++ > 255) return 0;
    return 1;
}

static __attribute__((noinline)) int save_value(HiveWriter *w, Key *key, unsigned end, const Unit *name,
                                                unsigned units, unsigned nk, unsigned *offset) {
    unsigned n = end, bytes = 0;
    const Unit *rest = name;
    int err = component(key->path, &n, &rest, 1);
    if (err) return err;
    uint8_t *record;
    err = read_all(key->path, LIMIT + 4, &record, &bytes);
    if (err) return err;
    int compact = is_compact(name);
    unsigned vk = bytes < 4 ? 0 : new_cell(w, 20 + (compact ? units : 2 * units));
    if (!vk) err = bytes < 4 ? CORRUPT : 8;
    else {
        put16(w, vk, 0x6b76);
        put16(w, vk + 2, (uint16_t)put_name(w->data + vk + 20, name, units, compact));
        put16(w, vk + 16, (uint16_t)compact);
        copy(w->data + vk + 12, record, 4);
        bytes -= 4;
        if (bytes <= 4) {
            put32(w, vk + 4, bytes | 0x80000000u);
            copy(w->data + vk + 8, record + 4, bytes);
        } else {
            unsigned at = new_cell(w, bytes);
            if (!at) err = 8;
            else {
                move_bytes(w->data + at, record + 4, bytes);
                put32(w, vk + 4, bytes);
                put32(w, vk + 8, hive_offset(at));
            }
        }
        *offset = hive_offset(vk);
        if (2 * units > get32(w->data + nk + 60)) put32(w, nk + 60, 2 * units);
        if (bytes > get32(w->data + nk + 64)) put32(w, nk + 64, bytes);
    }
    HeapFree(GetProcessHeap(), 0, record);
    return err;
}

// Windows looks keys up by binary search, so subkey lists are sorted.
static int name_order(const Unit *a, const Unit *b) {
    while (*a && *a == *b) { ++a; ++b; }
    return (int)*a - (int)*b;
}
static void sort_names(const Names *list, unsigned *order) {
    for (unsigned gap = list->count / 2; gap; gap /= 2)
        for (unsigned i = gap; i < list->count; ++i) {
            unsigned item = order[i], j = i;
            for (; j >= gap && name_order(record_name(list, order[j - gap]), record_name(list, item)) > 0; j -= gap)
                order[j] = order[j - gap];
            order[j] = item;
        }
}

static int save_key(HiveWriter *w, Key *key, unsigned end, const Unit *name, unsigned parent, unsigned *offset);
static __attribute__((noinline)) int save_children(HiveWriter *w, Key *key, unsigned end, unsigned nk) {
    Names names;
    // Volatile keys are not part of a saved hive.
    int err = gather(key, 1, 0, &names);
    if (err || !names.count) {
        if (!err) drop_names(&names);
        return err;
    }
    unsigned *order = HeapAlloc(GetProcessHeap(), 0, 2 * names.count * sizeof *order);
    if (!order) err = 8;
    unsigned *cells = order + names.count;
    for (unsigned i = 0, at = 0; !err && i < names.count; ++i, at = next_record(&names, at)) order[i] = at;
    if (!err) sort_names(&names, order);
    for (unsigned i = 0; !err && i < names.count; ++i) {
        unsigned units = get32(names.data + order[i]);
        err = save_key(w, key, end, record_name(&names, order[i]), hive_offset(nk), cells + i);
        key->path[end] = 0;
        if (2 * units > get32(w->data + nk + 52)) put32(w, nk + 52, 2 * units);
    }
    enum { LEAF = 500 };
    unsigned leaves = (names.count + LEAF - 1) / LEAF;
    unsigned index = !err && leaves > 1 ? new_cell(w, 4 + 4 * leaves) : 0;
    if (!err && leaves > 1 && (!index || leaves > 65535)) err = 8;
    if (index) {
        put16(w, index, 0x6972); // ri
        put16(w, index + 2, (uint16_t)leaves);
        put32(w, nk + 28, hive_offset(index));
    }
    for (unsigned leaf = 0; !err && leaf < leaves; ++leaf) {
        unsigned first = leaf * LEAF, count = names.count - first < LEAF ? names.count - first : LEAF;
        unsigned at = new_cell(w, 4 + 8 * count);
        if (!at) { err = 8; break; }
        put16(w, at, 0x666c); // lf: offset and the first four characters
        put16(w, at + 2, (uint16_t)count);
        for (unsigned i = 0; i < count; ++i) {
            const Unit *s = record_name(&names, order[first + i]);
            put32(w, at + 4 + 8 * i, cells[first + i]);
            for (unsigned j = 0; j < 4 && s[j]; ++j) w->data[at + 8 + 8 * i + j] = s[j] < 256 ? (uint8_t)s[j] : 0;
        }
        put32(w, index ? index + 4 + 4 * leaf : nk + 28, hive_offset(at));
    }
    if (!err) put32(w, nk + 20, names.count);
    if (order) HeapFree(GetProcessHeap(), 0, order);
    drop_names(&names);
    return err;
}

static __attribute__((noinline)) int save_values(HiveWriter *w, Key *key, unsigned end, unsigned nk) {
    Names names;
    int err = gather(key, 0, 0, &names);
    if (err) return err;
    unsigned list = names.count ? new_cell(w, 4 * names.count) : 0;
    if (names.count && !list) err = 8;
    for (unsigned i = 0, at = 0; !err && i < names.count; ++i, at = next_record(&names, at)) {
        unsigned vk = 0;
        err = save_value(w, key, end, record_name(&names, at), get32(names.data + at), nk, &vk);
        key->path[end] = 0;
        if (!err) put32(w, list + 4 * i, vk);
    }
    if (!err && list) {
        put32(w, nk + 36, names.count);
        put32(w, nk + 40, hive_offset(list));
    }
    drop_names(&names);
    return err;
}

static int save_key(HiveWriter *w, Key *key, unsigned end, const Unit *name, unsigned parent, unsigned *offset) {
    unsigned units = path_units(name), metadata[9];
    int compact = is_compact(name), root = !w->keys;
    if (!root) {
        const Unit *rest = name;
        int err = component(key->path, &end, &rest, 0);
        if (err) return err;
    }
    unsigned nk = new_cell(w, 76 + (compact ? units : 2 * units));
    if (!nk) return 8;
    ++w->keys;
    put16(w, nk, 0x6b6e);
    put16(w, nk + 2, (uint16_t)((root ? 0x0c : 0) | (compact ? 0x20 : 0)));
    if (key_times(key->path, metadata)) copy(w->data + nk + 4, metadata + 5, 8);
    put32(w, nk + 16, parent);
    put32(w, nk + 28, ~0u);
    put32(w, nk + 32, ~0u);
    put32(w, nk + 40, ~0u);
    put32(w, nk + 44, w->security);
    put32(w, nk + 48, ~0u);
    put16(w, nk + 72, (uint16_t)put_name(w->data + nk + 76, name, units, compact));
    if (offset) *offset = hive_offset(nk);
    int err = save_values(w, key, end, nk);
    return err ? err : save_children(w, key, end, nk);
}

// Owner Administrators, group SYSTEM. Both have full access, Everyone reads.
static const uint8_t hive_security[] = {
    1, 0, 4, 0x80, 20, 0, 0, 0, 36, 0, 0, 0, 0, 0, 0, 0, 48, 0, 0, 0,
    1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 32, 2, 0, 0,
    1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0,
    2, 0, 72, 0, 3, 0, 0, 0,
    0, 2, 24, 0, 0x3f, 0, 15, 0, 1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 32, 2, 0, 0,
    0, 2, 20, 0, 0x3f, 0, 15, 0, 1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0,
    0, 2, 20, 0, 0x19, 0, 2, 0, 1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0,
};

static int save_hive(Key *key, const Unit *file, unsigned mode) {
    HiveWriter w = {.used = 4096, .limit = 4096};
    unsigned sk = new_cell(&w, 20 + sizeof hive_security), root = 0;
    if (!sk) return 8;
    w.security = hive_offset(sk);
    put16(&w, sk, 0x6b73);
    put32(&w, sk + 4, w.security);
    put32(&w, sk + 8, w.security);
    put32(&w, sk + 16, sizeof hive_security);
    copy(w.data + sk + 20, hive_security, sizeof hive_security);
    int err = save_key(&w, key, path_units(key->path), L"ROOT", 0, &root);
    if (!err) {
        put32(&w, sk + 12, w.keys);
        if (w.limit > w.used) put32(&w, w.used, w.limit - w.used);
        put32(&w, 0, 0x66676572); // regf
        put32(&w, 4, 1);
        put32(&w, 8, 1);
        put32(&w, 20, 1);
        put32(&w, 24, 3);
        put32(&w, 32, 1);
        put32(&w, 36, root);
        put32(&w, 40, w.limit - 4096);
        put32(&w, 44, 1);
        unsigned sum = 0;
        for (unsigned i = 0; i < 508; i += 4) sum ^= get32(w.data + i);
        put32(&w, 508, sum);
        err = create_value(file, w.data, w.limit, mode);
        if (err == 29) DeleteFileW(file);
        else if (err == 80) err = 183;
    }
    HeapFree(GetProcessHeap(), 0, w.data);
    return err;
}
long API(RegSaveKeyExW, 16) RegSaveKeyExW(Handle h, const Unit *file, const void *security, unsigned flags) {
    (void)security;
    if (!file || !*file || !flags || flags > 4 || (flags & (flags - 1))) return INVALID;
    Key key;
    int err = privileged_key(h, &key);
    if (err) return err;
    return GetFileAttributesW(file) != ~0u ? EXISTS : save_hive(&key, file, 1);
}
long API(RegSaveKeyW, 12) RegSaveKeyW(Handle h, const Unit *file, const void *security) {
    return RegSaveKeyExW(h, file, security, 1);
}

// ---- Copy and rename
static __attribute__((noinline)) int copy_values(Key *from, unsigned nf, Key *to, unsigned nt) {
    Names names;
    int err = gather(from, 0, 0, &names);
    for (unsigned i = 0, at = 0; !err && i < names.count; ++i, at = next_record(&names, at)) {
        const Unit *a = record_name(&names, at), *b = a;
        unsigned source = nf, target = nt, bytes = 0;
        uint8_t *record;
        if ((err = component(from->path, &source, &a, 1)) || (err = component(to->path, &target, &b, 1)) ||
            (err = read_all(from->path, LIMIT + 4, &record, &bytes))) break;
        spell(to->path + nt + 2, record_name(&names, at));
        err = create_value(to->path, record, bytes, 1);
        if (err == 80 || err == 183) err = create_value(to->path, record, bytes, 2);
        HeapFree(GetProcessHeap(), 0, record);
    }
    if (names.data) drop_names(&names);
    from->path[nf] = 0;
    to->path[nt] = 0;
    return err;
}

static int copy_keys(Key *from, unsigned nf, Key *to, unsigned nt) {
    int err = copy_values(from, nf, to, nt);
    if (err) return err;
    Names names;
    err = gather(from, 1, !from->temporary, &names);
    if (err) return err;
    for (unsigned i = 0, at = 0; !err && i < names.count; ++i, at = next_record(&names, at)) {
        const Unit *a = record_name(&names, at), *b = a;
        int shadow = get32(names.data + at + 4) != 0;
        unsigned source = nf, target = nt;
        err = component(from->path, &source, &a, 0);
        if (!err) err = component(to->path, &target, &b, 0);
        if (err) break;
        if (shadow) { // the volatile child of a stored key
            copy(from->path, ram_root, ROOT_UNITS * sizeof(Unit));
            from->path[nf + 1] = 'T';
            from->temporary = 1;
        }
        spell(to->path + nt + 2, record_name(&names, at));
        err = directory(to->path);
        unspell(to->path + nt + 2);
        if (!err) err = copy_keys(from, source, to, target);
        if (shadow) {
            copy(from->path, disk_root, ROOT_UNITS * sizeof(Unit));
            from->temporary = 0;
        }
        from->path[nf] = 0;
        to->path[nt] = 0;
    }
    drop_names(&names);
    return err;
}

static int below(const Unit *path, const Unit *parent) {
    while (*parent && *path == *parent) { ++path; ++parent; }
    return !*parent && (!*path || *path == '\\');
}

long API(RegCopyTreeW, 12) RegCopyTreeW(Handle source, const Unit *name, Handle target) {
    Key from, to;
    Handle opened = source;
    int err = 0;
    if (name && *name) err = open_key(source, name, ACCESS_QUERY | ACCESS_ENUMERATE, 0, &opened, NULL);
    if (err) return err;
    err = resolve(opened, &from, ACCESS_QUERY | ACCESS_ENUMERATE);
    if (opened != source) RegCloseKey(opened);
    if (!err) err = resolve(target, &to, ACCESS_SET | ACCESS_CREATE);
    if (err) return err;
    unsigned uid;
    const unsigned need = ACCESS_SET | ACCESS_CREATE;
    if (!principal(&uid) || (to.root != USER && !administrator(uid)) || (to.access & need) != need ||
        from.system || from.package || to.system || to.package || !from.path[0] || !to.path[0]) return DENIED;
    if (below(to.path, from.path)) return INVALID;
    err = copy_keys(&from, path_units(from.path), &to, path_units(to.path));
    close_cursors(0, to.path, 1);
    changed(to.path, 5);
    return err;
}

// Open handles follow a renamed key.
static void retarget_handles(const Unit *old, unsigned units, const Unit *path) {
    unsigned length = path_units(path);
    for (unsigned p = 0; p < PAGES; ++p) {
        KeySlot *page = page_at(p, 0);
        for (unsigned i = 0; page && i < PAGE_KEYS; ++i) {
            unsigned id = __atomic_load_n(&page[i].id, __ATOMIC_ACQUIRE);
            if (id <= 1 || !__atomic_compare_exchange_n(&page[i].id, &id, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
                continue;
            Unit *open = page[i].key.path;
            unsigned total = path_units(open);
            if (below(open, old) && total - units + length < MAX_PATH_UNITS) {
                unsigned tail = total - units + 1;
                if (length > units)
                    while (tail--) open[length + tail] = open[units + tail];
                else copy(open + length, open + units, 2 * tail);
                copy(open, path, 2 * length);
            }
            __atomic_store_n(&page[i].id, id, __ATOMIC_RELEASE);
        }
    }
}

__attribute__((noinline)) static int rename_key(Handle h, const Unit *fresh) {
    if (!*fresh) return INVALID;
    for (const Unit *p = fresh; *p; ++p)
        if (*p == '\\') return INVALID;
    Key key;
    int err = lookup(h, &key);
    if (err) return err;
    unsigned uid;
    if (!principal(&uid) || (key.root != USER && !administrator(uid)) || key.system || key.package) return DENIED;
    Unit path[MAX_PATH_UNITS];
    unsigned units = path_units(key.path), n = units;
    while (n && key.path[n] != '\\') --n;
    if (n < ROOT_UNITS + 9) return DENIED; // a hive root
    unsigned marker = n + 1;
    copy(path, key.path, 2 * (units + 1));
    path[n] = 0;
    const Unit *spelling = fresh;
    err = component(path, &n, &fresh, 0);
    if (err) return err;
    if (key.path[marker] == 'T') path[marker] = 'T';
    if (equal(path, key.path)) return 0;
    close_cursors(0, key.path, 1);
    if (is_directory(path)) return DENIED;
    if (!key.temporary || in_app(path)) spell(path + marker + 1, spelling);
    int moved = key_move(key.path, path, 0);
    unspell(path + marker + 1);
    if (!moved) {
        unsigned error = GetLastError();
        return error == 183 ? DENIED : error ? (int)error : DENIED;
    }
    if (!key.temporary) { // keep volatile children with their parent
        Unit from[MAX_PATH_UNITS], to[MAX_PATH_UNITS];
        copy(from, key.path, 2 * (units + 1));
        copy(to, path, 2 * (n + 1));
        copy(from, ram_root, ROOT_UNITS * sizeof(Unit));
        copy(to, ram_root, ROOT_UNITS * sizeof(Unit));
        if (!in_app(from) && is_directory(from) && MoveFileExW(from, to, 0)) retarget_handles(from, units, to);
    }
    retarget_handles(key.path, units, path);
    changed(key.path, 1);
    changed(path, 1);
    return 0;
}

unsigned DECLARE NtRenameKey(Handle, const NtKeyString *);
long API(RegRenameKey, 12) RegRenameKey(Handle h, const Unit *name, const Unit *fresh) {
    if (!fresh || !*fresh) return INVALID;
    for (const Unit *p = fresh; *p; ++p)
        if (*p == '\\') return INVALID;
    if (root_id(h) && (!name || !*name)) return DENIED;
    Handle opened = h;
    int err = 0;
    if (name && *name) err = open_key(h, name, ACCESS_QUERY, 0, &opened, NULL);
    if (err) return err;
    unsigned units = 0;
    while (fresh[units]) ++units;
    if (units >= MAX_PATH_UNITS) err = TOO_LONG;
    NtKeyString label = {(uint16_t)(2 * units), (uint16_t)(2 * units), fresh};
    if (!err) err = key_error(NtRenameKey(opened, &label));
    if (opened != h) RegCloseKey(opened);
    return err;
}

// ---- Small wrappers
long API(RegOpenCurrentUser, 8) RegOpenCurrentUser(unsigned access, Handle *out) {
    return open_key(USER, NULL, access, 0, out, NULL);
}
long API(RegSetKeyValueW, 24) RegSetKeyValueW(Handle h, const Unit *key, const Unit *name, unsigned type,
                                              const void *data, unsigned bytes) {
    Handle opened = h;
    long err = key && *key ? open_key(h, key, ACCESS_SET, 1, &opened, NULL) : 0;
    if (err) return err;
    err = RegSetValueExW(opened, name, 0, type, data, bytes);
    if (opened != h) RegCloseKey(opened);
    return err;
}
long API(RegDeleteKeyValueW, 12) RegDeleteKeyValueW(Handle h, const Unit *key, const Unit *name) {
    Handle opened = h;
    long err = key && *key ? open_key(h, key, ACCESS_SET, 0, &opened, NULL) : 0;
    if (err) return err;
    err = RegDeleteValueW(opened, name);
    if (opened != h) RegCloseKey(opened);
    return err;
}
long API(RegDeleteKeyValueA, 12) RegDeleteKeyValueA(Handle h, const char *key, const char *name) {
    Unit path[MAX_PATH_UNITS], label[MAX_PATH_UNITS];
    if (!from_ansi(key, path) || !from_ansi(name, label)) return TOO_LONG;
    return RegDeleteKeyValueW(h, key ? path : NULL, name ? label : NULL);
}

// ---- Application hives, see registry_app.h
static void app_key(const App *a, Key *key) {
    *key = (Key){.root = USER, .access = 0xf003f, .view = sizeof(Handle) == 8 ? VIEW_64 : VIEW_32};
    copy(key->path, disk_root, sizeof disk_root);
    key->path[ROOT_UNITS] = '\\';
    key->path[ROOT_UNITS + 1] = 'A';
    copy(key->path + ROOT_UNITS + 2, a->id, sizeof a->id);
}
// The old file stays until the new one is complete.
static int app_write(App *a) {
    Key key;
    Unit temp[sizeof a->store->file / sizeof(Unit) + 8];
    app_key(a, &key);
    unsigned n = path_units(a->store->file);
    copy(temp, a->store->file, 2 * n);
    copy(temp + n, L".new", 10);
    int err = save_hive(&key, temp, 2);
    if (!err && !MoveFileExW(temp, a->store->file, 1)) {
        err = (int)GetLastError();
        DeleteFileW(temp);
    }
    if (!err) a->store->dirty = 0;
    return err;
}
static int app_save(const Unit *path) {
    const Unit *rest;
    App *a = app_enter(path, &rest);
    if (!a) return INVALID_HANDLE;
    int err = a->store->dirty ? app_write(a) : 0;
    app_leave(a);
    return err;
}
static void app_drop(App *a) { // held once by the caller
    UnmapViewOfFile(a->store);
    CloseHandle(a->section);
    ReleaseMutex(a->mutex);
    CloseHandle(a->mutex);
    *a = (App){0};
    app_unlock();
}
static __attribute__((noinline)) void app_change(const Unit *path, int change) {
    const Unit *rest;
    App *a = app_enter(path, &rest);
    if (!a) return;
    a->handles += (unsigned)change;
    if (a->handles || a->held > 1) {
        app_leave(a);
        return;
    }
    if (a->store->dirty) app_write(a);
    app_drop(a);
}
static void app_count(const Unit *path, int change) {
    if (in_app(path)) app_change(path, change);
}
// The process ends with keys open. The hives go before anyone who waits for
// the process continues, so that the next one can load them alone.
void wxe_registry_exit(void) {
    for (App *a = apps; a < apps + 16; ++a) {
        if (!__atomic_load_n(&a->store, __ATOMIC_ACQUIRE)) continue;
        app_lock();
        if (!a->store) {
            app_unlock();
            continue;
        }
        if (!a->held++) WaitForSingleObject(a->mutex, ~0u);
        if (a->store->dirty) app_write(a);
        if (a->held > 1) app_leave(a); // inside a call of this thread
        else app_drop(a);
    }
}

static __attribute__((noinline)) int app_load(App *a, const Unit *file, unsigned units, unsigned options) {
    static const Unit mutex[] = L"WXEAppHiveLock-", section[] = L"WXEAppHive-";
    Unit name[40];
    unsigned n = sizeof mutex / sizeof(Unit) - 1;
    copy(name, mutex, sizeof mutex);
    copy(name + n, a->id, sizeof a->id);
    if (!(a->mutex = CreateMutexW(NULL, 0, name))) return (int)GetLastError();
    n = sizeof section / sizeof(Unit) - 1;
    copy(name, section, sizeof section);
    copy(name + n, a->id, sizeof a->id);
    WaitForSingleObject(a->mutex, ~0u);
    a->held = 1;
    int err = 0;
    a->section = CreateFileMappingW((Handle)-1, NULL, 0x04000004, 0, APP_BYTES, name); // SEC_RESERVE
    AppStore *s = a->section ? MapViewOfFile(a->section, 2, 0, 0, 0) : NULL;
    if (!s || !VirtualAlloc(s, APP_CHUNK, 0x1000, 4)) err = (int)GetLastError();
    else if (s->magic == APP_MAGIC) {
        if (!equal(s->file, file)) err = 1450; // two names with one number
        else if (s->exclusive || options) err = EXISTS;
        a->store = s;
    } else {
        for (unsigned i = 0; i < APP_CLASSES; ++i) s->spare[i] = 0;
        s->used = (sizeof *s + 15) & ~15u;
        s->committed = APP_CHUNK;
        s->exclusive = options;
        copy(s->file, file, 2 * (units + 1));
        a->store = s;
        s->root = app_node(a);
        // A new or empty file becomes a hive without keys.
        unsigned metadata[9];
        int present = GetFileAttributesExW(file, 0, metadata);
        if (present && (metadata[7] || metadata[8])) {
            Key key;
            app_key(a, &key);
            err = load_hive(&key, file);
            s->dirty = 0;
        } else err = app_write(a);
        if (!err) s->magic = APP_MAGIC;
    }
    if (!err) return 0;
    a->store = NULL;
    if (s) UnmapViewOfFile(s);
    if (a->section) CloseHandle(a->section);
    ReleaseMutex(a->mutex);
    CloseHandle(a->mutex);
    *a = (App){0};
    return err;
}

long API(RegLoadAppKeyW, 20) RegLoadAppKeyW(const Unit *file, Handle *out, unsigned access, unsigned options,
                                            unsigned reserved) {
    if (!file || !*file || !out || (options & ~1u) || reserved) return INVALID;
    *out = 0;
    Unit full[520];
    unsigned units = GetFullPathNameW(file, 512, full, NULL), uid;
    if (!units || units >= 512) return units ? TOO_LONG : (long)GetLastError();
    if (!principal(&uid)) return DENIED;
    uint64_t id = 0xcbf29ce484222325u ^ uid;
    for (unsigned i = 0; i < units; ++i) id = (id ^ wxe_uppercase(full[i])) * 0x100000001b3u;
    Unit text[APP_ID + 1];
    for (unsigned i = 0; i < APP_ID; ++i, id <<= 4) text[i] = "0123456789ABCDEF"[(unsigned)(id >> 32) >> 28];
    text[APP_ID] = 0;
    app_lock();
    App *a = NULL, *spare = NULL;
    for (App *p = apps; p < apps + 16; ++p) {
        if (!p->store) spare = p;
        else if (equal(p->id, text)) a = p;
    }
    int err = 0;
    if (a) {
        if (a->store->exclusive || options) err = EXISTS;
        else if (!equal(a->store->file, full)) err = 1450;
        else if (!a->held++) WaitForSingleObject(a->mutex, ~0u);
    } else if ((a = spare)) {
        copy(a->id, text, sizeof text);
        err = app_load(a, full, units, options);
    } else err = 4;
    if (err) {
        app_unlock();
        return err;
    }
    // The key goes through the same checks of its access as any other.
    Key key;
    Handle whole;
    app_key(a, &key);
    err = publish(&key, &whole);
    if (!--a->held) ReleaseMutex(a->mutex);
    app_unlock();
    if (err) return err;
    long result = open_nt(whole, L"", access, 0, out, NULL);
    RegCloseKey(whole);
    return result;
}
long API(RegLoadAppKeyA, 20) RegLoadAppKeyA(const char *file, Handle *out, unsigned access, unsigned options,
                                            unsigned reserved) {
    Unit path[MAX_PATH_UNITS];
    if (!file || !from_ansi(file, path)) return file ? TOO_LONG : INVALID;
    return RegLoadAppKeyW(path, out, access, options, reserved);
}
