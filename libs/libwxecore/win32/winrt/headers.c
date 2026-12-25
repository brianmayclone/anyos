// SPDX-License-Identifier: MIT
#include "headers.h"
#include "text.h"
#include "web_ids.h"
__declspec(dllimport) void Sleep(u32);
void *malloc(size_t);
void free(void *);
u32 WindowsDeleteString(void *);
u32 WindowsDuplicateString(void *, void **);
u32 wxe_package_activation(const u16 *, u32, const void *, void **);
static const RtId u64_id = {0x6755e376, 0x53bb, 0x568b, {0xa1, 0x1d, 0x17, 0x23, 0x98, 0x68, 0x30, 0x9e}};
enum { ENTRY_LIMIT = 4096, VALUE_LIMIT = 65536 };
#define MAP(f) ((RtMap *)(f)->owner)

static const RtClass kinds[4], object_view, string_view;
static int objects(const RtMap *m) { return m->base.type == &kinds[MAP_OBJECTS] || m->base.type == &object_view; }
static void lock(RtMap *m) {
    while (__atomic_exchange_n(&m->lock, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void unlock(RtMap *m) { __atomic_store_n(&m->lock, 0, __ATOMIC_RELEASE); }
static u32 share(int object, void *value, void **out) {
    if (!object) return WindowsDuplicateString(value, out);
    rt_keep(*out = value);
    return 0;
}
static void forget(int object, void *value) {
    if (object) rt_drop(value);
    else WindowsDeleteString(value);
}
static int same_key(void *a, void *b, int exact) {
    u32 n, m;
    const u16 *x = text_units(a, &n), *y = text_units(b, &m);
    if (n != m) return 0;
    for (u32 i = 0; i < n; ++i) {
        u32 p = x[i], q = y[i];
        if (!exact && p >= 'A' && p <= 'Z') p |= 32;
        if (!exact && q >= 'A' && q <= 'Z') q |= 32;
        if (p != q) return 0;
    }
    return 1;
}
static u32 find(const RtMap *m, void *key) {
    u32 i = 0;
    while (i < m->count && !same_key(m->entries[i].key, key, objects(m))) ++i;
    return i;
}
// With the lock held. Takes the value over when it succeeds.
static u32 store(RtMap *m, void *key, void *value) {
    u32 at = find(m, key);
    if (at < m->count) {
        forget(objects(m), m->entries[at].value);
        m->entries[at].value = value;
        ++m->version;
        return 0;
    }
    if (m->count == ENTRY_LIMIT) return RT_BOUNDS;
    if (m->count == m->room) {
        u32 room = m->room ? m->room * 2 : 8;
        RtEntry *more = malloc(room * sizeof *more);
        if (!more) return RT_MEMORY;
        if (m->count) __builtin_memcpy(more, m->entries, m->count * sizeof *more);
        free(m->entries);
        m->entries = more;
        m->room = room;
    }
    u32 e = WindowsDuplicateString(key, &m->entries[m->count].key);
    if (e) return e;
    m->entries[m->count++].value = value;
    ++m->version;
    return 0;
}
static void map_drop(RtObject *o) {
    RtMap *m = (RtMap *)o;
    for (u32 i = 0; i < m->count; ++i) {
        WindowsDeleteString(m->entries[i].key);
        forget(objects(m), m->entries[i].value);
    }
    free(m->entries);
}

// ---- Checks of a header line
static int name_valid(void *name) {
    u32 n;
    const u16 *s = text_units(name, &n);
    for (u32 i = 0; i < n; ++i) {
        u32 c = s[i];
        int word = (c >= '0' && c <= '9') || ((c | 32) >= 'a' && (c | 32) <= 'z');
        for (const char *p = "!#$%&'*+-.^_`|~"; !word && *p; ++p) word = c == (u8)*p;
        if (!word) return 0;
    }
    return n > 0;
}
static int value_valid(void *value) {
    u32 n;
    const u16 *s = text_units(value, &n);
    for (u32 i = 0; i < n; ++i)
        if ((s[i] < 32 && s[i] != 9) || s[i] == 127) return 0;
    return n <= VALUE_LIMIT;
}
static int ascii_same(const char *a, u32 n, const char *b) {
    for (u32 i = 0; i < n; ++i) {
        u8 x = (u8)a[i], y = (u8)b[i];
        if (!y || (x >= 'A' && x <= 'Z' ? x | 32 : x) != (y >= 'A' && y <= 'Z' ? y | 32 : y)) return 0;
    }
    return !b[n];
}
int rt_content_name(const char *name, u32 n) {
    static const char *const names[] = {"Content-Disposition", "Content-Encoding", "Content-Language", "Content-Length",
        "Content-Location", "Content-MD5", "Content-Range", "Content-Type", "Expires", "Last-Modified"};
    for (u32 i = 0; i < sizeof names / sizeof *names; ++i)
        if (ascii_same(name, n, names[i])) return 1;
    return 0;
}
u32 rt_map_append(RtMap *m, void *name, void *value) {
    if (!name_valid(name) || !value_valid(value)) return RT_INVALID;
    lock(m);
    u32 at = find(m, name), n, k, e;
    void *next = NULL;
    if (at == m->count) {
        e = WindowsDuplicateString(value, &next);
    } else {
        const u16 *a = text_units(m->entries[at].value, &n), *b = text_units(value, &k);
        u16 *both = n + k + 2 <= VALUE_LIMIT ? malloc((n + k + 2) * 2) : NULL;
        e = both ? 0 : RT_MEMORY;
        if (both) {
            u32 name_length, used = n;
            char cookie = 0;
            const u16 *s = text_units(name, &name_length);
            if (name_length == 6) {
                cookie = 1;
                for (u32 i = 0; i < 6; ++i) cookie &= (s[i] | 32) == (u8)"cookie"[i];
            }
            __builtin_memcpy(both, a, n * 2);
            if (n && k) {
                both[used++] = cookie ? ';' : ',';
                both[used++] = ' ';
            }
            __builtin_memcpy(both + used, b, k * 2);
            e = text_new(both, used + k, &next);
            free(both);
        }
    }
    if (!e && (e = store(m, name, next))) WindowsDeleteString(next);
    unlock(m);
    return e;
}
static u32 ascii_text(const char *s, void **out) {
    u32 n = 0;
    while (s[n]) ++n;
    return text_from_utf8(s, n, out);
}
u32 rt_map_put(RtMap *m, const char *name, const char *value, u32 length) {
    void *key = NULL, *text = NULL;
    u32 e = ascii_text(name, &key);
    if (!e) e = text_from_utf8(value, length, &text);
    if (!e) e = rt_map_append(m, key, text);
    WindowsDeleteString(key);
    WindowsDeleteString(text);
    return e;
}
u32 rt_map_get(RtMap *m, const char *name, void **value) {
    void *key;
    *value = NULL;
    u32 e = ascii_text(name, &key);
    if (e) return e;
    lock(m);
    u32 at = find(m, key);
    if (at < m->count) e = WindowsDuplicateString(m->entries[at].value, value);
    unlock(m);
    WindowsDeleteString(key);
    return e;
}
static u32 replace(RtMap *m, const char *name, void *value) {
    void *key, *copy = NULL;
    u32 n;
    if (!value_valid(value)) return RT_INVALID;
    u32 e = ascii_text(name, &key);
    if (!e) e = WindowsDuplicateString(value, &copy);
    text_units(value, &n);
    lock(m);
    u32 at = find(m, key);
    if (!e && !n) {
        if (at < m->count) {
            WindowsDeleteString(m->entries[at].key);
            WindowsDeleteString(m->entries[at].value);
            m->entries[at] = m->entries[--m->count];
            ++m->version;
        }
    } else if (!e && (e = store(m, key, copy))) {
        WindowsDeleteString(copy);
    }
    unlock(m);
    WindowsDeleteString(key);
    return e;
}
u32 rt_map_wire(RtMap *m, char **lines, u32 *length) {
    char *all = NULL;
    u32 used = 0, e = 0;
    lock(m);
    for (u32 i = 0; !e && i < m->count; ++i) {
        char *key = NULL, *value = NULL;
        u32 n = 0, k = 0;
        e = text_to_utf8(m->entries[i].key, &key, &n);
        if (!e) e = text_to_utf8(m->entries[i].value, &value, &k);
        char *more = e ? NULL : malloc((size_t)used + n + k + 5);
        if (!e && !more) e = RT_MEMORY;
        if (more) {
            if (used) __builtin_memcpy(more, all, used);
            __builtin_memcpy(more + used, key, n);
            __builtin_memcpy(more + used + n, ": ", 2);
            __builtin_memcpy(more + used + n + 2, value, k);
            __builtin_memcpy(more + used + n + k + 2, "\r\n", 3);
            used += n + k + 4;
            free(all);
            all = more;
        }
        free(key);
        free(value);
    }
    unlock(m);
    if (e) {
        free(all);
        all = NULL;
        used = 0;
    }
    *lines = all;
    *length = used;
    return e;
}
static RtMap *copy_map(RtMap *m, const RtClass *type) {
    RtMap *c = (RtMap *)rt_new(type);
    if (!c) return NULL;
    lock(m);
    u32 e = 0;
    for (u32 i = 0; !e && i < m->count; ++i) {
        void *value;
        e = share(objects(m), m->entries[i].value, &value);
        if (!e && (e = store(c, m->entries[i].key, value))) forget(objects(m), value);
    }
    unlock(m);
    if (!e) return c;
    rt_release(&c->base.face[0]);
    return NULL;
}
u32 rt_map_merge(RtMap *to, RtMap *from) {
    RtMap *c = copy_map(from, from->base.type);
    if (!c) return RT_MEMORY;
    u32 e = 0;
    lock(to);
    for (u32 i = 0; !e && i < c->count; ++i) {
        void *value;
        if (find(to, c->entries[i].key) < to->count) continue;
        e = WindowsDuplicateString(c->entries[i].value, &value);
        if (!e && (e = store(to, c->entries[i].key, value))) WindowsDeleteString(value);
    }
    unlock(to);
    rt_release(&c->base.face[0]);
    return e;
}

// ---- IMap, IMapView
static u32 map_lookup(RtFace *f, void *key, void **out) {
    if (!out) return RT_POINTER;
    RtMap *m = MAP(f);
    *out = NULL;
    lock(m);
    u32 at = find(m, key), e = at < m->count ? share(objects(m), m->entries[at].value, out) : RT_BOUNDS;
    unlock(m);
    return e;
}
static u32 map_size(RtFace *f, u32 *out) { return out ? (*out = MAP(f)->count, 0) : RT_POINTER; }
static u32 map_has(RtFace *f, void *key, u8 *out) {
    if (!out) return RT_POINTER;
    lock(MAP(f));
    *out = find(MAP(f), key) < MAP(f)->count;
    unlock(MAP(f));
    return 0;
}
static u32 map_view(RtFace *f, void **out) {
    if (!out) return RT_POINTER;
    return rt_give((RtObject *)copy_map(MAP(f), objects(MAP(f)) ? &object_view : &string_view), out);
}
static u32 map_insert(RtFace *f, void *key, void *value, u8 *replaced) {
    RtMap *m = MAP(f);
    void *copy;
    if (!replaced) return RT_POINTER;
    *replaced = 0;
    if (!objects(m) && (!name_valid(key) || !value_valid(value))) return RT_INVALID;
    u32 e = share(objects(m), value, &copy);
    if (e) return e;
    lock(m);
    u8 had = find(m, key) < m->count;
    e = store(m, key, copy);
    unlock(m);
    if (e) forget(objects(m), copy);
    else *replaced = had;
    return e;
}
static u32 map_remove(RtFace *f, void *key) {
    RtMap *m = MAP(f);
    lock(m);
    u32 at = find(m, key);
    int found = at < m->count;
    RtEntry old = {0};
    if (found) {
        old = m->entries[at];
        --m->count;
        for (u32 i = at; i < m->count; ++i) m->entries[i] = m->entries[i + 1];
        ++m->version;
    }
    unlock(m);
    if (!found) return RT_BOUNDS;
    WindowsDeleteString(old.key);
    forget(objects(m), old.value);
    return 0;
}
static u32 map_clear(RtFace *f) {
    RtMap *m = MAP(f);
    lock(m);
    RtMap old = {.base.type = m->base.type, .count = m->count, .entries = m->entries};
    m->count = m->room = 0;
    m->entries = NULL;
    ++m->version;
    unlock(m);
    map_drop(&old.base);
    return 0;
}
static u32 view_split(RtFace *f, void **a, void **b) {
    (void)f;
    if (!a || !b) return RT_POINTER;
    *a = *b = NULL; // A small view is not split.
    return 0;
}

// ---- IIterable: a walk over a copy, so changes do not disturb it
typedef struct { RtObject base; RtMap *map; u32 at; } Walk;
typedef struct { RtObject base; RtMap *map; u32 at; } Pair;
#define WALK(f) ((Walk *)(f)->owner)
#define PAIR(f) ((Pair *)(f)->owner)
static void walk_drop(RtObject *o) { rt_release(&((Walk *)o)->map->base.face[0]); }
static u32 pair_key(RtFace *f, void **out) {
    return out ? WindowsDuplicateString(PAIR(f)->map->entries[PAIR(f)->at].key, out) : RT_POINTER;
}
static u32 pair_value(RtFace *f, void **out) {
    RtMap *m = PAIR(f)->map;
    return out ? share(objects(m), m->entries[PAIR(f)->at].value, out) : RT_POINTER;
}
static void *const pair_methods[] = {RT_BASE, (void *)pair_key, (void *)pair_value};
static const u16 pair_name[] = L"Windows.Foundation.Collections.IKeyValuePair`2", walk_name[] = L"Windows.Foundation.Collections.IIterator`1";
static const RtClass text_pair = {pair_name, sizeof(Pair), 1, {{&id_StringPair, pair_methods}}, walk_drop};
static const RtClass object_pair = {pair_name, sizeof(Pair), 1, {{&id_ObjectPair, pair_methods}}, walk_drop};
static u32 walk_pair(Walk *w, u32 at, void **out) {
    *out = NULL;
    if (at >= w->map->count) return RT_BOUNDS;
    Pair *p = (Pair *)rt_new(objects(w->map) ? &object_pair : &text_pair);
    if (!p) return RT_MEMORY;
    rt_retain(&w->map->base.face[0]);
    p->map = w->map;
    p->at = at;
    return rt_give(&p->base, out);
}
static u32 walk_current(RtFace *f, void **out) { return out ? walk_pair(WALK(f), WALK(f)->at, out) : RT_POINTER; }
static u32 walk_has(RtFace *f, u8 *out) { return out ? (*out = WALK(f)->at < WALK(f)->map->count, 0) : RT_POINTER; }
static u32 walk_next(RtFace *f, u8 *out) {
    if (!out) return RT_POINTER;
    *out = 0;
    if (WALK(f)->at >= WALK(f)->map->count) return RT_BOUNDS;
    ++WALK(f)->at;
    return walk_has(f, out);
}
static u32 walk_many(RtFace *f, u32 cap, void **items, u32 *count) {
    if (!count || (cap && !items)) return RT_POINTER;
    u32 e = 0, n = 0;
    while (n < cap && WALK(f)->at < WALK(f)->map->count && !(e = walk_pair(WALK(f), WALK(f)->at, items + n))) {
        ++n;
        ++WALK(f)->at;
    }
    *count = n;
    return e;
}
static void *const walk_methods[] = {RT_BASE, (void *)walk_current, (void *)walk_has, (void *)walk_next, (void *)walk_many};
static const RtClass text_walk = {walk_name, sizeof(Walk), 1, {{&id_StringPairIterator, walk_methods}}, walk_drop};
static const RtClass object_walk = {walk_name, sizeof(Walk), 1, {{&id_ObjectPairIterator, walk_methods}}, walk_drop};
static u32 map_first(RtFace *f, void **out) {
    if (!out) return RT_POINTER;
    *out = NULL;
    int object = objects(MAP(f));
    RtMap *copy = copy_map(MAP(f), object ? &object_view : &string_view);
    if (!copy) return RT_MEMORY;
    Walk *w = (Walk *)rt_new(object ? &object_walk : &text_walk);
    if (!w) {
        rt_release(&copy->base.face[0]);
        return RT_MEMORY;
    }
    w->map = copy;
    return rt_give(&w->base, out);
}

// ---- Members of the header collections
static u32 add_header(RtFace *f, void *name, void *value) {
    if (MAP(f)->base.type == &kinds[MAP_REQUEST]) {
        char *plain;
        u32 n, e = text_to_utf8(name, &plain, &n);
        int wrong = !e && rt_content_name(plain, n); // These belong to the content.
        free(plain);
        if (e || wrong) return e ? e : RT_INVALID;
    }
    return rt_map_append(MAP(f), name, value);
}
static u32 try_header(RtFace *f, void *name, void *value, u8 *done) {
    if (!done) return RT_POINTER;
    *done = 0;
    u32 e = add_header(f, name, value);
    if (e == RT_INVALID) return 0;
    *done = !e;
    return e;
}
// A typed member that this module does not know. A value that is not set reads
// as null; one that is set is not hidden.
static u32 typed(RtFace *f, const char *name, void **out) {
    void *text;
    u32 n;
    if (!out) return RT_POINTER;
    *out = NULL;
    u32 e = rt_map_get(MAP(f), name, &text);
    if (e) return e;
    text_units(text, &n);
    WindowsDeleteString(text);
    return n ? RT_NOT_IMPLEMENTED : 0;
}
static u32 unset(RtFace *f, const char *name, void *value) { return value ? RT_NOT_IMPLEMENTED : replace(MAP(f), name, NULL); }
#define TYPED(id, name) \
    static u32 get_##id(RtFace *f, void **out) { return typed(f, name, out); } \
    static u32 put_##id(RtFace *f, void *value) { return unset(f, name, value); }
TYPED(authorization, "Authorization")
TYPED(date, "Date")
TYPED(host, "Host")
TYPED(since, "If-Modified-Since")
TYPED(unmodified, "If-Unmodified-Since")
TYPED(forwards, "Max-Forwards")
TYPED(proxy, "Proxy-Authorization")
TYPED(age, "Age")
TYPED(retry, "Retry-After")
TYPED(disposition, "Content-Disposition")
TYPED(md5, "Content-MD5")
TYPED(range, "Content-Range")
TYPED(expires, "Expires")
TYPED(modified, "Last-Modified")
static u32 no_list(RtFace *f, void **out) {
    (void)f;
    if (!out) return RT_POINTER;
    *out = NULL;
    return RT_NOT_IMPLEMENTED;
}
static u32 get_from(RtFace *f, void **out) { return out ? rt_map_get(MAP(f), "From", out) : RT_POINTER; }
static u32 put_from(RtFace *f, void *value) { return replace(MAP(f), "From", value); }

// Addresses are Windows.Foundation.Uri objects.
static u32 uri_member(RtMap *m, const char *name, void **out) {
    static const u16 uri[] = L"Windows.Foundation.Uri";
    static const RtId making = {0x44a9796f, 0x723e, 0x4fdf, {0xa2, 0x18, 0x03, 0x3e, 0x75, 0xb0, 0xc0, 0x84}};
    void *text, *factory;
    u32 n;
    if (!out) return RT_POINTER;
    *out = NULL;
    u32 e = rt_map_get(m, name, &text);
    if (e) return e;
    text_units(text, &n);
    if (n && !(e = wxe_package_activation(uri, sizeof uri / 2 - 1, &making, &factory))) {
        // What is not a complete address reads as not set.
        if (((u32 (*)(void *, void *, void **))(*(void *const *const *)factory)[6])(factory, text, out)) *out = NULL;
        rt_drop(factory);
    }
    WindowsDeleteString(text);
    return e;
}
static u32 set_uri(RtMap *m, const char *name, void *uri) {
    void *text = NULL;
    u32 e = uri ? ((u32 (*)(void *, void **))(*(void *const *const *)uri)[6])(uri, &text) : 0;
    if (!e) e = replace(m, name, text);
    WindowsDeleteString(text);
    return e;
}
#define ADDRESS(id, name) \
    static u32 get_##id(RtFace *f, void **out) { return uri_member(MAP(f), name, out); } \
    static u32 put_##id(RtFace *f, void *uri) { return set_uri(MAP(f), name, uri); }
ADDRESS(referer, "Referer")
ADDRESS(location, "Location")
ADDRESS(content_location, "Content-Location")

// ---- Content-Length as IReference<UInt64>
typedef struct { RtObject base; uint64_t value; } Number;
static u32 number_value(RtFace *f, uint64_t *out) { return out ? (*out = ((Number *)f->owner)->value, 0) : RT_POINTER; }
static void *const number_methods[] = {RT_BASE, (void *)number_value};
static const RtClass number_class = {L"Windows.Foundation.IReference`1<UInt64>", sizeof(Number), 1, {{&u64_id, number_methods}}, NULL};
static u32 get_size(RtFace *f, void **out) {
    void *text;
    u32 n;
    if (!out) return RT_POINTER;
    *out = NULL;
    u32 e = rt_map_get(MAP(f), "Content-Length", &text);
    if (e) return e;
    const u16 *s = text_units(text, &n);
    uint64_t v = 0;
    int good = n && n < 19;
    for (u32 i = 0; good && i < n; ++i) {
        good = s[i] >= '0' && s[i] <= '9';
        v = v * 10 + s[i] - '0';
    }
    WindowsDeleteString(text);
    if (!good) return 0;
    Number *number = (Number *)rt_new(&number_class);
    if (number) number->value = v;
    return rt_give((RtObject *)number, out);
}
static u32 put_size(RtFace *f, void *reference) {
    if (!reference) return replace(MAP(f), "Content-Length", NULL);
    uint64_t v;
    u32 e = ((u32 (*)(void *, uint64_t *))(*(void *const *const *)reference)[6])(reference, &v);
    if (e) return e;
    char digits[24];
    u32 at = sizeof digits;
    do digits[--at] = (char)('0' + v % 10); while (v /= 10);
    void *text;
    e = text_from_utf8(digits + at, sizeof digits - at, &text);
    if (!e) e = replace(MAP(f), "Content-Length", text);
    WindowsDeleteString(text);
    return e;
}

// ---- Content-Encoding
typedef struct { RtObject base; RtMap *map; } Coding;
static void coding_drop(RtObject *o) { rt_release(&((Coding *)o)->map->base.face[0]); }
static u32 coding_add(RtFace *f, void *value) {
    u32 n;
    const u16 *s = text_units(value, &n);
    for (u32 i = 0; i < n; ++i)
        if (!((s[i] >= '0' && s[i] <= '9') || ((s[i] | 32) >= 'a' && (s[i] | 32) <= 'z') || s[i] == '-' || s[i] == ',' || s[i] == ' '))
            return RT_INVALID;
    if (!n) return RT_INVALID;
    void *key;
    u32 e = ascii_text("Content-Encoding", &key);
    if (!e) e = rt_map_append(((Coding *)f->owner)->map, key, value);
    WindowsDeleteString(key);
    return e;
}
static u32 coding_try(RtFace *f, void *value, u8 *done) {
    if (!done) return RT_POINTER;
    u32 e = coding_add(f, value);
    *done = !e;
    return e == RT_INVALID ? 0 : e;
}
static void *const coding_methods[] = {RT_BASE, (void *)coding_add, (void *)coding_try};
static const RtClass coding_class = {L"Windows.Web.Http.Headers.HttpContentCodingHeaderValueCollection", sizeof(Coding), 1,
    {{&id_IHttpContentCodingHeaderValueCollection, coding_methods}}, coding_drop};
static u32 get_coding(RtFace *f, void **out) {
    if (!out) return RT_POINTER;
    Coding *c = (Coding *)rt_new(&coding_class);
    if (c) {
        rt_retain(f);
        c->map = MAP(f);
    }
    return rt_give((RtObject *)c, out);
}

// ---- Media type: "type/subtype; charset=x"
typedef struct { RtObject base; void *type, *rest; } Media; // rest starts with ';' or is empty
#define MEDIA(f) ((Media *)(f)->owner)
static const u16 media_name[] = L"Windows.Web.Http.Headers.HttpMediaTypeHeaderValue";
static void media_drop(RtObject *o) {
    WindowsDeleteString(((Media *)o)->type);
    WindowsDeleteString(((Media *)o)->rest);
}
static u32 media_text(RtFace *f, void **out) {
    u32 n, m;
    if (!out) return RT_POINTER;
    const u16 *a = text_units(MEDIA(f)->type, &n), *b = text_units(MEDIA(f)->rest, &m);
    u16 *both = malloc((n + m + 1) * 2);
    *out = NULL;
    if (!both) return RT_MEMORY;
    __builtin_memcpy(both, a, n * 2);
    __builtin_memcpy(both + n, b, m * 2);
    u32 e = text_new(both, n + m, out);
    free(both);
    return e;
}
static u32 media_type(RtFace *f, void **out) { return out ? WindowsDuplicateString(MEDIA(f)->type, out) : RT_POINTER; }
static int media_valid(const u16 *s, u32 n) {
    u32 slash = 0;
    for (u32 i = 0; i < n; ++i) {
        if (s[i] == '/') {
            if (slash || !i || i == n - 1) return 0;
            slash = 1;
        } else if (s[i] <= 32 || s[i] >= 127 || s[i] == ';' || s[i] == ',' || s[i] == '"' || s[i] == '=') return 0;
    }
    return slash;
}
static u32 set_media_type(RtFace *f, void *value) {
    u32 n;
    void *copy;
    const u16 *s = text_units(value, &n);
    if (!media_valid(s, n)) return RT_INVALID;
    u32 e = WindowsDuplicateString(value, &copy);
    if (e) return e;
    WindowsDeleteString(MEDIA(f)->type);
    MEDIA(f)->type = copy;
    return 0;
}
static u32 media_charset(RtFace *f, void **out) {
    u32 n;
    if (!out) return RT_POINTER;
    *out = NULL;
    const u16 *s = text_units(MEDIA(f)->rest, &n);
    for (u32 i = 0; i + 8 <= n; ++i) {
        u32 k = 0;
        while (k < 8 && (s[i + k] >= 'A' && s[i + k] <= 'Z' ? s[i + k] | 32 : s[i + k]) == (u8)"charset="[k]) ++k;
        if (k < 8 || (i && s[i - 1] != ' ' && s[i - 1] != ';')) continue;
        u32 from = i + 8, quoted = from < n && s[from] == '"';
        from += quoted;
        u32 to = from;
        while (to < n && (quoted ? s[to] != '"' : s[to] != ';' && s[to] != ' ')) ++to;
        return text_new(s + from, to - from, out);
    }
    return 0;
}
static u32 set_charset(RtFace *f, void *value) {
    u32 n;
    const u16 *s = text_units(value, &n);
    u16 text[80] = L"; charset=";
    if (n > 60) return RT_INVALID;
    for (u32 i = 0; i < n; ++i) {
        if (s[i] <= 32 || s[i] >= 127 || s[i] == ';' || s[i] == '"') return RT_INVALID;
        text[10 + i] = s[i];
    }
    void *old, *next = NULL;
    u32 have, e = media_charset(f, &old);
    text_units(old, &have);
    WindowsDeleteString(old);
    text_units(MEDIA(f)->rest, &n);
    if (n && !have) return RT_NOT_IMPLEMENTED; // other parameters without a character set
    text_units(value, &n);
    if (!e && n) e = text_new(text, 10 + n, &next);
    if (e) return e;
    WindowsDeleteString(MEDIA(f)->rest);
    MEDIA(f)->rest = next;
    return 0;
}
static void *const media_methods[] = {RT_BASE, (void *)media_charset, (void *)set_charset, (void *)media_type, (void *)set_media_type, (void *)no_list};
static void *const media_string[] = {RT_BASE, (void *)media_text};
static const RtClass media_class = {media_name, sizeof(Media), 2,
    {{&id_IHttpMediaTypeHeaderValue, media_methods}, {&id_IStringable, media_string}}, media_drop};
static u32 media_parse(RtFace *f, void *text, void **out) {
    (void)f;
    if (!out) return RT_POINTER;
    *out = NULL;
    u32 n, end = 0;
    const u16 *s = text_units(text, &n);
    while (n && *s == ' ') ++s, --n;
    while (end < n && s[end] != ';') ++end;
    u32 type = end;
    while (type && s[type - 1] == ' ') --type;
    if (!media_valid(s, type) || !value_valid(text)) return RT_INVALID;
    Media *m = (Media *)rt_new(&media_class);
    if (!m) return RT_MEMORY;
    u32 e = text_new(s, type, &m->type);
    if (!e) e = text_new(s + end, n - end, &m->rest);
    if (e) rt_release(&m->base.face[0]);
    return e ? e : rt_give(&m->base, out);
}
static u32 media_try(RtFace *f, void *text, void **out, u8 *done) {
    if (!done) return RT_POINTER;
    u32 e = media_parse(f, text, out);
    *done = !e;
    return e == RT_INVALID ? 0 : e;
}
static u32 media_create(RtFace *f, void *type, void **out) {
    u32 n;
    const u16 *s = text_units(type, &n);
    if (out) *out = NULL;
    return media_valid(s, n) ? media_parse(f, type, out) : RT_INVALID;
}
static u32 get_type(RtFace *f, void **out) {
    void *text;
    u32 n;
    if (!out) return RT_POINTER;
    *out = NULL;
    u32 e = rt_map_get(MAP(f), "Content-Type", &text);
    if (e) return e;
    text_units(text, &n);
    if (n && media_parse(f, text, out)) *out = NULL;
    WindowsDeleteString(text);
    return 0;
}
static u32 put_type(RtFace *f, void *media) {
    void *string, *text = NULL;
    if (!media) return replace(MAP(f), "Content-Type", NULL);
    u32 e = rt_ask(media, &id_IStringable, &string);
    if (e) return e;
    e = ((u32 (*)(void *, void **))(*(void *const *const *)string)[6])(string, &text);
    if (!e) e = replace(MAP(f), "Content-Type", text);
    WindowsDeleteString(text);
    rt_drop(string);
    return e;
}

// ---- Classes
#define P (void *)
static void *const request_methods[] = {RT_BASE, P no_list, P no_list, P no_list, P get_authorization, P put_authorization,
    P no_list, P no_list, P no_list, P get_date, P put_date, P no_list, P get_from, P put_from, P get_host, P put_host,
    P get_since, P put_since, P get_unmodified, P put_unmodified, P get_forwards, P put_forwards, P get_proxy, P put_proxy,
    P get_referer, P put_referer, P no_list, P no_list, P add_header, P try_header};
static void *const response_methods[] = {RT_BASE, P get_age, P put_age, P no_list, P no_list, P no_list, P get_date, P put_date,
    P get_location, P put_location, P no_list, P get_retry, P put_retry, P no_list, P no_list, P add_header, P try_header};
static void *const content_methods[] = {RT_BASE, P get_disposition, P put_disposition, P get_coding, P no_list, P get_size, P put_size,
    P get_content_location, P put_content_location, P get_md5, P put_md5, P get_range, P put_range, P get_type, P put_type,
    P get_expires, P put_expires, P get_modified, P put_modified, P add_header, P try_header};
static void *const map_methods[] = {RT_BASE, P map_lookup, P map_size, P map_has, P map_view, P map_insert, P map_remove, P map_clear};
static void *const view_methods[] = {RT_BASE, P map_lookup, P map_size, P map_has, P view_split};
static void *const pairs_methods[] = {RT_BASE, P map_first};
#define HEADERS(name, id, methods) {L"Windows.Web.Http.Headers." name, sizeof(RtMap), 3, \
    {{&id, methods}, {&id_StringMap, map_methods}, {&id_StringPairs, pairs_methods}}, map_drop}
static const RtClass kinds[4] = {
    [MAP_REQUEST] = HEADERS("HttpRequestHeaderCollection", id_IHttpRequestHeaderCollection, request_methods),
    [MAP_RESPONSE] = HEADERS("HttpResponseHeaderCollection", id_IHttpResponseHeaderCollection, response_methods),
    [MAP_CONTENT] = HEADERS("HttpContentHeaderCollection", id_IHttpContentHeaderCollection, content_methods),
    [MAP_OBJECTS] = {L"Windows.Foundation.Collections.IMap`2", sizeof(RtMap), 2,
                     {{&id_ObjectMap, map_methods}, {&id_ObjectPairs, pairs_methods}}, map_drop},
};
static const u16 view_name[] = L"Windows.Foundation.Collections.IMapView`2";
static const RtClass string_view = {view_name, sizeof(RtMap), 2, {{&id_StringView, view_methods}, {&id_StringPairs, pairs_methods}}, map_drop};
static const RtClass object_view = {view_name, sizeof(RtMap), 2, {{&id_ObjectView, view_methods}, {&id_ObjectPairs, pairs_methods}}, map_drop};
RtMap *rt_map(RtMapKind kind) { return (RtMap *)rt_new(&kinds[kind]); }
RtMap *rt_map_of(void *object, RtMapKind kind) {
    RtFace *f = object;
    return f && f->methods == kinds[kind].faces[0].methods ? MAP(f) : NULL;
}
static void *const media_making[] = {RT_BASE, P media_create};
static void *const media_statics[] = {RT_BASE, P media_parse, P media_try};
static const RtClass media_factory = {media_name, sizeof(RtObject), 2,
    {{&id_IHttpMediaTypeHeaderValueStatics, media_statics}, {&id_IHttpMediaTypeHeaderValueFactory, media_making}}, NULL};
u32 rt_headers_activation(const u16 *name, u32 length, const RtId *id, void **out) {
    if (!text_is(name, length, media_name)) return 0x80040154u;
    if (!id) return RT_NOT_IMPLEMENTED;
    RtObject *o = rt_new(&media_factory);
    if (!o) return RT_MEMORY;
    u32 e = rt_query(&o->face[0], id, out);
    rt_release(&o->face[0]);
    return e;
}
