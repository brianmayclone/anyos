// SPDX-License-Identifier: MIT
#include "dispatcher.h"
#include "link_properties.h"
extern void *malloc(size_t);
extern void free(void *);
void *__stdcall CoTaskMemAlloc(size_t);

enum { POINTER = (int)0x80004003u, INVALID = (int)0x80070057u, OOM = (int)0x8007000eu,
       BAD_TYPE = (int)0x80020008u, TOO_LARGE = (int)0x800700dfu };
enum { VERSION = 0x53505331, BLOCK_HEAD = 8, STORAGE_HEAD = 24, VALUE_HEAD = 13, END = 4 };
enum { VT_BSTR = 8, VT_LPSTR = 30, VT_LPWSTR = 31, VT_CLSID = 72 };
struct LinkProperty {
    LinkProperty *next;
    LinkKey key;
    uint16_t type;
    uint32_t size; // of the data, a multiple of four
    uint8_t data[];
};

// Bytes of a value without a length of its own, -1 for other types.
static int fixed_size(uint16_t type) {
    switch (type) {
    case 1: return 0; // VT_NULL
    case 16: case 17: return 1;
    case 2: case 11: case 18: return 2;
    case 3: case 4: case 10: case 19: case 22: case 23: return 4;
    case 5: case 6: case 7: case 20: case 21: case 64: return 8;
    case VT_CLSID: return 16;
    default: return -1;
    }
}
static uint32_t load(const uint8_t *p) { return p[0] | p[1] << 8 | p[2] << 16 | (uint32_t)p[3] << 24; }
static uint8_t *store(uint8_t *p, uint32_t value) {
    for (unsigned i = 0; i < 4; ++i, value >>= 8) *p++ = (uint8_t)value;
    return p;
}
static int same(const LinkGuid *a, const LinkGuid *b) { return !__builtin_memcmp(a, b, sizeof *a); }
static LinkProperty **find(LinkProperties *list, const LinkKey *key) {
    LinkProperty **p = &list->first;
    while (*p && ((*p)->key.id != key->id || !same(&(*p)->key.format, &key->format))) p = &(*p)->next;
    return p;
}
// An upper bound: every value counts as if it had a storage of its own.
static uint32_t cost(uint32_t size) { return STORAGE_HEAD + VALUE_HEAD + size + END; }

// Replaces the property. The caller fills the data of the result.
static uint32_t put(LinkProperties *list, const LinkKey *key, uint16_t type, uint32_t size, LinkProperty **out) {
    LinkProperty **at = find(list, key), *old = *at;
    uint32_t rest = list->bytes - (old ? cost(old->size) : 0);
    if (type && (size > LINK_PROPERTY_BYTES || rest + cost(size) > LINK_PROPERTY_BYTES - BLOCK_HEAD - END)) return TOO_LARGE;
    LinkProperty *item = NULL;
    if (type) {
        if (!(item = malloc(sizeof *item + size))) return OOM;
        *item = (LinkProperty){old ? old->next : NULL, *key, type, size};
        __builtin_memset(item->data, 0, size);
        rest += cost(size);
    }
    *at = item ? item : old ? old->next : NULL;
    list->bytes = rest;
    if (old) free(old);
    if (out) *out = item;
    return 0;
}

uint32_t link_properties_count(const LinkProperties *list) {
    uint32_t n = 0;
    for (const LinkProperty *p = list->first; p; p = p->next) ++n;
    return n;
}
uint32_t link_properties_at(const LinkProperties *list, uint32_t index, LinkKey *key) {
    if (!key) return POINTER;
    const LinkProperty *p = list->first;
    while (p && index--) p = p->next;
    if (!p) return INVALID;
    *key = p->key;
    return 0;
}
uint32_t link_properties_get(const LinkProperties *list, const LinkKey *key, LinkVariant *value) {
    if (!key || !value) return POINTER;
    *value = (LinkVariant){0};
    const LinkProperty *p = *find((LinkProperties *)list, key);
    if (!p) return 0; // VT_EMPTY
    int fixed = fixed_size(p->type);
    if (fixed >= 0 && fixed <= 8) __builtin_memcpy(&value->number, p->data, (unsigned)fixed);
    else {
        uint32_t skip = fixed < 0 ? 4 : 0, n = p->size - skip;
        uint8_t *copy = CoTaskMemAlloc(n + 2);
        if (!copy) return OOM;
        __builtin_memcpy(copy, p->data + skip, n);
        copy[n] = copy[n + 1] = 0;
        value->pointer = copy;
    }
    value->type = p->type;
    return 0;
}
uint32_t link_properties_set(LinkProperties *list, const LinkKey *key, const LinkVariant *value) {
    if (!key || !value) return POINTER;
    uint16_t type = value->type;
    if (!type) return put(list, key, 0, 0, NULL);
    // The property system keeps every text as VT_LPWSTR, so a BSTR becomes one.
    // Setup programs give the AppUserModelID that way. No BSTR is an empty text.
    static const uint16_t none[1];
    const LinkVariant text_value = {.type = VT_LPWSTR, .pointer = value->pointer ? value->pointer : (void *)none};
    if (type == VT_BSTR) value = &text_value, type = VT_LPWSTR;
    const void *from = &value->number;
    uint32_t bytes = 0, units = 0;
    int fixed = fixed_size(type), text = type == VT_LPSTR || type == VT_LPWSTR;
    if (fixed < 0 && !text) return BAD_TYPE;
    if (fixed < 0 || type == VT_CLSID) {
        if (!(from = value->pointer)) return INVALID;
        if (type == VT_LPSTR) while (units < LINK_PROPERTY_BYTES && ((const char *)from)[units++]) {}
        if (type == VT_LPWSTR) while (units < LINK_PROPERTY_BYTES && ((const uint16_t *)from)[units++]) {}
        if (units == LINK_PROPERTY_BYTES) return TOO_LARGE;
    }
    bytes = !text ? (uint32_t)fixed : type == VT_LPWSTR ? 2 * units : units;
    LinkProperty *item;
    uint32_t hr = put(list, key, type, (text ? 4 : 0) + ((bytes + 3) & ~3u), &item);
    if (hr) return hr;
    if (text) store(item->data, units);
    __builtin_memcpy(item->data + (text ? 4 : 0), from, bytes);
    return 0;
}
void link_properties_clear(LinkProperties *list) {
    while (list->first) {
        LinkProperty *p = list->first;
        list->first = p->next;
        free(p);
    }
    list->bytes = 0;
}

// Values with the same format share one storage.
static int storage_starts(const LinkProperties *list, const LinkProperty *item) {
    const LinkProperty *p = list->first;
    while (!same(&p->key.format, &item->key.format)) p = p->next;
    return p == item;
}
uint8_t *link_properties_write(const LinkProperties *list, uint8_t *out) {
    if (!list->first) return out;
    uint8_t *block = out;
    out = store(out + 4, LINK_PROPERTY_BLOCK);
    for (const LinkProperty *p = list->first; p; p = p->next) {
        if (!storage_starts(list, p)) continue;
        uint8_t *storage = out;
        out = store(out + 4, VERSION);
        __builtin_memcpy(out, &p->key.format, 16);
        out += 16;
        for (const LinkProperty *v = p; v; v = v->next) {
            if (!same(&v->key.format, &p->key.format)) continue;
            out = store(out, VALUE_HEAD + v->size);
            out = store(out, v->key.id);
            *out++ = 0;
            out = store(out, v->type);
            __builtin_memcpy(out, v->data, v->size);
            out += v->size;
        }
        out = store(out, 0);
        store(storage, (uint32_t)(out - storage));
    }
    out = store(out, 0);
    store(block, (uint32_t)(out - block));
    return out;
}

static int valid(uint16_t type, const uint8_t *data, uint32_t size) {
    int fixed = fixed_size(type);
    if (fixed >= 0) return size >= (uint32_t)fixed;
    if (type != VT_LPSTR && type != VT_LPWSTR) return 0;
    return size >= 4 && load(data) <= (size - 4) / (type == VT_LPWSTR ? 2 : 1);
}
static void read_storage(LinkProperties *list, const LinkGuid *format, const uint8_t *data, uint32_t size) {
    while (size >= 4) {
        uint32_t n = load(data);
        if (n < VALUE_HEAD || n > size) return;
        uint32_t bytes = n - VALUE_HEAD;
        uint16_t type = (uint16_t)load(data + 9);
        LinkKey key = {*format, load(data + 4)};
        LinkProperty *item;
        // Types without a meaning here are left out.
        if (valid(type, data + VALUE_HEAD, bytes) && !put(list, &key, type, (bytes + 3) & ~3u, &item))
            __builtin_memcpy(item->data, data + VALUE_HEAD, bytes);
        data += n, size -= n;
    }
}
void link_properties_read(LinkProperties *list, const uint8_t *data, uint32_t size) {
    // Properties of this format have names instead of numbers.
    static const LinkGuid named = {{5,0xd5,0xcd,0xd5,0x9c,0x2e,0x1b,0x10,0x93,0x97,8,0,0x2b,0x2c,0xf9,0xae}};
    while (size >= STORAGE_HEAD) {
        uint32_t n = load(data);
        LinkGuid format;
        if (n < STORAGE_HEAD || n > size || load(data + 4) != VERSION) return;
        __builtin_memcpy(&format, data + 8, 16);
        if (!same(&format, &named)) read_storage(list, &format, data + STORAGE_HEAD, n - STORAGE_HEAD);
        data += n, size -= n;
    }
}
