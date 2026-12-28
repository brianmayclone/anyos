// SPDX-License-Identifier: MIT
// What an OLE container needs around the objects it embeds: running
// state, drawing, class information from the registry, advise holders and the
// class identifier of a storage.
#include "dispatcher.h"
typedef uint8_t u8;
typedef struct { int left, top, right, bottom; } Rect;
typedef struct { u16 clipboard; void *device; u32 aspect; int32_t index; u32 medium; } Format;
typedef struct { u32 medium; void *data, *release; } Medium;
typedef struct { Format format; u32 flags; void *sink; u32 cookie; } Connection;
typedef struct { int32_t verb; u16 *name; u32 flags, attributes; } Verb;
typedef struct { u16 *name; u32 type; uint64_t size, times[3]; u32 mode, locks, class_id[4], state, reserved; } StorageInfo;
#ifdef _M_IX86
#define CDECL __cdecl // the unit is built for methods, which are __stdcall
_Static_assert(sizeof(Format) == 20 && sizeof(Connection) == 32 && sizeof(Verb) == 16, "OLE layouts");
_Static_assert(sizeof(StorageInfo) == 72 && offsetof(StorageInfo, class_id) == 48, "STATSTG layout");
#else
#define CDECL
_Static_assert(sizeof(Format) == 32 && sizeof(Connection) == 56 && sizeof(Verb) == 24, "OLE layouts");
_Static_assert(sizeof(StorageInfo) == 80 && offsetof(StorageInfo, class_id) == 56, "STATSTG layout");
#endif
extern void *CDECL malloc(size_t);
extern void *CDECL realloc(void *, size_t);
extern void CDECL free(void *);
int StringFromGUID2(const void *, u16 *, int);
u32 CLSIDFromString(const u16 *, void *);
long RegOpenKeyExW(uintptr_t, const u16 *, u32, u32, uintptr_t *);
long RegQueryValueExW(uintptr_t, const u16 *, u32 *, u32 *, void *, u32 *);
long RegEnumKeyExW(uintptr_t, u32, u16 *, u32 *, u32 *, u16 *, u32 *, void *);
long RegCloseKey(uintptr_t);
long RegCreateKeyExW(uintptr_t, const u16 *, u32, const u16 *, u32, u32, const void *, uintptr_t *, u32 *);
long RegSetValueExW(uintptr_t, const u16 *, u32, u32, const void *, u32);
long RegDeleteKeyW(uintptr_t, const u16 *);
void CoTaskMemFree(void *);
void *GlobalFree(void *);
int DeleteObject(uintptr_t);

enum { FALSE_RESULT = 1, NO_INTERFACE = 0x80004002, POINTER = 0x80004003, FAILED = 0x80004005, NOMEM = 0x8007000e,
       BAD_ARG = 0x80070057, NO_CONNECTION = 0x80040004, NO_VERBS = 0x80040180, NOT_REGISTERED = 0x80040154 };
#define SHARED(first) {first, 0, 0xc0, 0x46000000}
static const u32 id_unknown[4] = SHARED(0), id_enum_verbs[4] = SHARED(0x104), id_enum_connections[4] = SHARED(0x105),
                 id_view[4] = SHARED(0x10d), id_sink[4] = SHARED(0x10f), id_data_holder[4] = SHARED(0x110),
                 id_ole_holder[4] = SHARED(0x111), id_runnable[4] = SHARED(0x126);

static int same(const void *a, const u32 *b) { return !__builtin_memcmp(a, b, 16); }
#define METHOD(object, index, ...) ((u32 (*)(void *, ##__VA_ARGS__))(*(void *const *const *)(object))[index])
static void retain(void *o) { if (o) METHOD(o, 1)(o); }
static void drop(void *o) { if (o) METHOD(o, 2)(o); }
static void *query(void *o, const u32 *id) {
    void *out = NULL;
    return o && (int)METHOD(o, 0, const void *, void **)(o, id, &out) >= 0 ? out : NULL;
}

void WIN(ReleaseStgMedium, 4) ReleaseStgMedium(Medium *m) {
    enum { MEMORY = 1, FILE = 2, STREAM = 4, STORAGE = 8, GDI = 16, METAFILE = 32 };
    if (!m) return;
    // With an owner, the owner frees everything but interfaces and names.
    if (m->medium == STREAM || m->medium == STORAGE) {
        drop(m->data);
    } else if (m->medium == FILE) {
        CoTaskMemFree(m->data);
    } else if (!m->release && m->data) {
        // GDI creates no metafiles here, only the picture's memory exists.
        if (m->medium == MEMORY || m->medium == METAFILE) GlobalFree(m->data);
        else if (m->medium == GDI) DeleteObject((uintptr_t)m->data);
    }
    drop(m->release);
    *m = (Medium){0};
}

// Objects without IRunnableObject always run and have nothing to switch.
u32 WIN(OleSetContainedObject, 8) OleSetContainedObject(void *object, int contained) {
    if (!object) return BAD_ARG;
    void *run = query(object, id_runnable);
    if (!run) return 0;
    u32 hr = METHOD(run, 7, int)(run, contained);
    drop(run);
    return hr;
}
u32 WIN(OleRun, 4) OleRun(void *object) {
    if (!object) return BAD_ARG;
    void *run = query(object, id_runnable);
    if (!run) return 0;
    u32 hr = METHOD(run, 4, void *)(run, NULL);
    drop(run);
    return hr;
}
int WIN(OleIsRunning, 4) OleIsRunning(void *object) {
    if (!object) return 0;
    void *run = query(object, id_runnable);
    if (!run) return 1;
    int running = (int)METHOD(run, 5)(run);
    drop(run);
    return running;
}
u32 WIN(OleLockRunning, 12) OleLockRunning(void *object, int lock, int close) {
    if (!object) return BAD_ARG;
    void *run = query(object, id_runnable);
    if (!run) return 0;
    u32 hr = METHOD(run, 6, int, int)(run, lock, close);
    drop(run);
    return hr;
}

// A lock is one more reference on the object's identity. Unlocking an object
// that holds no lock must not take a reference away from someone else.
typedef struct Lock { struct Lock *next; void *identity; u32 count; } Lock;
static Lock *locks;
static u32 busy;
static void enter(void) { while (__atomic_exchange_n(&busy, 1, __ATOMIC_ACQUIRE)) Sleep(0); }
static void leave(void) { __atomic_store_n(&busy, 0, __ATOMIC_RELEASE); }
// Tells a server that counts its clients with IExternalConnection.
static void connection(void *object, int lock, int last) {
    static const u32 external[4] = SHARED(0x19);
    void *counted = query(object, external);
    if (!counted) return;
    if (lock) METHOD(counted, 3, u32, u32)(counted, 1, 0);
    else METHOD(counted, 4, u32, u32, int)(counted, 1, 0, last);
    drop(counted);
}
u32 WIN(CoLockObjectExternal, 12) CoLockObjectExternal(void *object, int lock, int last) {
    if (!object) return BAD_ARG;
    void *identity = query(object, id_unknown);
    if (!identity) return NO_INTERFACE;
    Lock *fresh = lock ? malloc(sizeof *fresh) : NULL, *unused = fresh;
    int release = !lock ? 0 : -1;
    enter();
    Lock **at = &locks;
    while (*at && (*at)->identity != identity) at = &(*at)->next;
    if (lock && *at) {
        ++(*at)->count;
        release = 0;
    } else if (lock && fresh) {
        *fresh = (Lock){locks, identity, 1};
        locks = fresh;
        unused = NULL;
        release = 0;
    } else if (!lock && *at) {
        release = 1;
        if (!--(*at)->count) {
            unused = *at;
            *at = unused->next;
        }
    }
    leave();
    free(unused);
    if (lock ? release >= 0 : release > 0) connection(identity, lock, last);
    // A new lock keeps the reference from the query above.
    if (!lock || release < 0) drop(identity);
    if (release > 0) drop(identity);
    return release < 0 ? NOMEM : 0;
}
u32 WIN(OleNoteObjectVisible, 8) OleNoteObjectVisible(void *object, int visible) {
    return CoLockObjectExternal(object, visible, 1);
}

u32 WIN(OleDraw, 16) OleDraw(void *object, u32 aspect, uintptr_t dc, const Rect *bounds) {
    if (!object) return BAD_ARG;
    void *view = query(object, id_view);
    if (!view) return 0x80040057; // DV_E_NOIVIEWOBJECT
    u32 hr = METHOD(view, 3, u32, int32_t, void *, void *, uintptr_t, uintptr_t, const Rect *, const Rect *, void *, uintptr_t)(
        view, aspect, -1, NULL, NULL, 0, dc, bounds, NULL, NULL, 0);
    drop(view);
    return hr;
}

// ---- class information ----
static uintptr_t open_class(const void *class_id, const u16 *below) {
    u16 path[96] = u"CLSID\\";
    int n = 6 + StringFromGUID2(class_id, path + 6, 40) - 1;
    for (; below && *below && n < 95; ++below) path[n++] = *below;
    path[n] = 0;
    uintptr_t key;
    return RegOpenKeyExW(0x80000000u, path, 0, 0x20019, &key) ? 0 : key;
}
// The key's default value, or NULL. The caller frees it.
static u16 *read_text(uintptr_t key) {
    u32 type, bytes = 0;
    if (RegQueryValueExW(key, NULL, NULL, &type, NULL, &bytes) || (type != 1 && type != 2)) return NULL;
    u16 *text = malloc(bytes + 2);
    if (!text) return NULL;
    if (RegQueryValueExW(key, NULL, NULL, &type, text, &bytes)) {
        free(text);
        return NULL;
    }
    text[bytes / 2] = 0;
    return text;
}
static int32_t number(const u16 **at) {
    const u16 *s = *at;
    while (*s == ' ') ++s;
    int minus = *s == '-';
    s += minus;
    u32 n = 0;
    while (*s >= '0' && *s <= '9') n = n * 10 + (*s++ - '0');
    *at = s;
    return (int32_t)(minus ? 0 - n : n);
}
u32 WIN(OleRegGetMiscStatus, 12) OleRegGetMiscStatus(const void *class_id, u32 aspect, u32 *status) {
    if (!status) return POINTER;
    *status = 0;
    if (!class_id) return BAD_ARG;
    uintptr_t key = open_class(class_id, NULL);
    if (!key) return NOT_REGISTERED;
    RegCloseKey(key);
    // The value for one aspect replaces the general one.
    u16 path[] = u"\\MiscStatus\\0";
    u32 digit = aspect == 1 || aspect == 2 || aspect == 4 || aspect == 8 ? aspect : 0;
    path[12] = (u16)('0' + digit);
    for (int k = digit ? 0 : 1; k < 2; ++k) {
        if (k) path[11] = 0;
        if (!(key = open_class(class_id, path))) continue;
        u16 *text = read_text(key);
        RegCloseKey(key);
        if (!text) continue;
        const u16 *at = text;
        *status = (u32)number(&at);
        free(text);
        break;
    }
    return 0;
}
u32 WIN(OleRegGetUserType, 12) OleRegGetUserType(const void *class_id, u32 form, u16 **name) {
    if (!name) return POINTER;
    *name = NULL;
    if (!class_id) return BAD_ARG;
    uintptr_t key = form == 2   ? open_class(class_id, u"\\AuxUserType\\2")
                    : form == 3 ? open_class(class_id, u"\\AuxUserType\\3")
                                : 0;
    if (key) {
        *name = read_text(key);
        RegCloseKey(key);
        if (*name) return 0;
    }
    if (!(key = open_class(class_id, NULL))) return NOT_REGISTERED;
    *name = read_text(key);
    RegCloseKey(key);
    return *name ? 0 : FAILED;
}
u32 WIN(CoGetTreatAsClass, 8) CoGetTreatAsClass(const void *class_id, void *result) {
    if (!class_id || !result) return BAD_ARG;
    __builtin_memmove(result, class_id, 16);
    uintptr_t key = open_class(class_id, u"\\TreatAs");
    if (!key) return FALSE_RESULT;
    u16 *text = read_text(key);
    RegCloseKey(key);
    if (!text) return FALSE_RESULT;
    u8 found[16];
    u32 hr = CLSIDFromString(text, found);
    free(text);
    if (!hr) __builtin_memcpy(result, found, 16);
    return hr;
}
// Lets one class stand in for another. The class itself, or none, ends that.
u32 WIN(CoTreatAsClass, 8) CoTreatAsClass(const void *class_id, const void *other) {
    static const u8 none[16];
    enum { WRITE = 0x20006, WRITE_FAILED = 0x80040151u }; // REGDB_E_WRITEREGDB
    if (!class_id || !other) return BAD_ARG;
    uintptr_t key = open_class(class_id, NULL), below;
    if (!key) return NOT_REGISTERED;
    long error;
    if (!__builtin_memcmp(other, none, 16) || !__builtin_memcmp(other, class_id, 16)) {
        error = RegDeleteKeyW(key, u"TreatAs");
        if (error == 2) error = 0; // it stood for itself already
    } else if (!(error = RegCreateKeyExW(key, u"TreatAs", 0, NULL, 0, WRITE, NULL, &below, NULL))) {
        u16 text[40];
        error = RegSetValueExW(below, NULL, 0, 1, text, (u32)StringFromGUID2(other, text, 40) * 2);
        RegCloseKey(below);
    }
    RegCloseKey(key);
    return error ? WRITE_FAILED : 0;
}

// ---- enumerators over a private copy ----
typedef struct {
    const void *const *table;
    int references;
    u32 count, at, size;
    const u32 *id;
    u8 items[];
} List;
static u16 *copy_text(const u16 *text) {
    u32 n = 0;
    while (text[n]) ++n;
    u16 *copy = malloc((n + 1) * 2);
    return copy ? __builtin_memcpy(copy, text, (n + 1) * 2) : NULL;
}
static void *copy_device(const void *device) { // DVTARGETDEVICE starts with its size
    void *copy = device ? malloc(*(const u32 *)device) : NULL;
    return copy ? __builtin_memcpy(copy, device, *(const u32 *)device) : NULL;
}
static int duplicate(const List *l, void *to, const void *from) {
    __builtin_memcpy(to, from, l->size);
    if (l->id == id_enum_verbs) {
        Verb *v = to;
        return !v->name || (v->name = copy_text(v->name));
    }
    Connection *c = to;
    const void *device = c->format.device;
    if (device && !(c->format.device = copy_device(device))) return 0;
    retain(c->sink);
    return 1;
}
static void discard(const List *l, void *item) {
    if (l->id == id_enum_verbs) {
        free(((Verb *)item)->name);
    } else {
        free(((Connection *)item)->format.device);
        drop(((Connection *)item)->sink);
    }
}
static u32 list_query(void *self, const void *id, void **out) {
    List *l = self;
    if (!out) return POINTER;
    *out = NULL;
    if (!id || (!same(id, id_unknown) && !same(id, l->id))) return NO_INTERFACE;
    __atomic_add_fetch(&l->references, 1, __ATOMIC_RELAXED);
    *out = self;
    return 0;
}
static u32 list_retain(void *self) { return (u32)__atomic_add_fetch(&((List *)self)->references, 1, __ATOMIC_RELAXED); }
static u32 list_release(void *self) {
    List *l = self;
    u32 n = (u32)__atomic_sub_fetch(&l->references, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    for (u32 k = 0; k < l->count; ++k) discard(l, l->items + k * l->size);
    free(l);
    return 0;
}
static u32 list_next(void *self, u32 wanted, void *items, u32 *fetched) {
    List *l = self;
    if (fetched) *fetched = 0;
    if (!items) return POINTER;
    if (!fetched && wanted != 1) return BAD_ARG;
    u32 n = 0;
    for (; n < wanted && l->at < l->count; ++n, ++l->at)
        if (!duplicate(l, (u8 *)items + n * l->size, l->items + l->at * l->size)) {
            while (n) discard(l, (u8 *)items + --n * l->size), --l->at;
            return NOMEM;
        }
    if (fetched) *fetched = n;
    return n == wanted ? 0 : FALSE_RESULT;
}
static u32 list_skip(void *self, u32 n) {
    List *l = self;
    u32 left = l->count - l->at;
    l->at += n < left ? n : left;
    return n <= left ? 0 : FALSE_RESULT;
}
static u32 list_reset(void *self) { return ((List *)self)->at = 0; }
static u32 list_clone(void *self, void **out);
static const void *const list_table[] = {list_query, list_retain, list_release, list_next, list_skip, list_reset, list_clone};
// Copies `count` items; those without a sink (free slots) are left out.
static u32 make_list(const u32 *id, const void *items, u32 count, void **out) {
    u32 size = id == id_enum_verbs ? sizeof(Verb) : sizeof(Connection);
    List *l = malloc(sizeof *l + (size_t)count * size);
    if (!l) return NOMEM;
    *l = (List){list_table, 1, 0, 0, size, id};
    for (u32 k = 0; k < count; ++k) {
        const u8 *from = (const u8 *)items + k * size;
        if (id == id_enum_connections && !((const Connection *)from)->sink) continue;
        if (!duplicate(l, l->items + l->count * size, from)) {
            list_release(l);
            return NOMEM;
        }
        ++l->count;
    }
    *out = l;
    return 0;
}
static u32 list_clone(void *self, void **out) {
    List *l = self;
    if (!out) return POINTER;
    *out = NULL;
    u32 hr = make_list(l->id, l->items, l->count, out);
    if (!hr) ((List *)*out)->at = l->at;
    return hr;
}

// Verb keys: CLSID\{…}\Verb\<number> = "name, menu flags, attributes".
u32 WIN(OleRegEnumVerbs, 8) OleRegEnumVerbs(const void *class_id, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!class_id) return BAD_ARG;
    uintptr_t key = open_class(class_id, NULL);
    if (!key) return NOT_REGISTERED;
    RegCloseKey(key);
    if (!(key = open_class(class_id, u"\\Verb"))) return NO_VERBS;
    enum { MOST = 64 };
    Verb verbs[MOST];
    u32 count = 0;
    for (u32 k = 0; count < MOST; ++k) {
        u16 name[16];
        u32 n = 16;
        uintptr_t sub;
        long error = RegEnumKeyExW(key, k, name, &n, NULL, NULL, NULL, NULL);
        if (error == 234) continue; // longer than any number
        if (error) break;
        if (RegOpenKeyExW(key, name, 0, 0x20019, &sub)) continue;
        u16 *text = read_text(sub);
        RegCloseKey(sub);
        if (!text) continue;
        const u16 *at = name;
        Verb v = {number(&at), text, 0, 0};
        u16 *end = text;
        while (*end && *end != ',') ++end;
        if (*end) {
            *end = 0;
            at = end + 1;
            v.flags = (u32)number(&at);
            while (*at && *at != ',') ++at;
            if (*at) ++at, v.attributes = (u32)number(&at);
        }
        u32 place = count++;
        for (; place && verbs[place - 1].verb > v.verb; --place) verbs[place] = verbs[place - 1];
        verbs[place] = v;
    }
    RegCloseKey(key);
    u32 hr = count ? make_list(id_enum_verbs, verbs, count, out) : NO_VERBS;
    while (count) free(verbs[--count].name);
    return hr;
}

// ---- advise holders ----
// The table of an IOleAdviseHolder or an IDataAdviseHolder. They belong to one
// apartment, as the objects using them do. Sinks may unadvise while called.
typedef struct { const void *const *table; int references; u32 size; Connection *items; } Holder;
static const void *const ole_holder_table[], *const data_holder_table[];
static u32 holder_retain(void *self) { return (u32)__atomic_add_fetch(&((Holder *)self)->references, 1, __ATOMIC_RELAXED); }
static u32 holder_release(void *self) {
    Holder *h = self;
    u32 n = (u32)__atomic_sub_fetch(&h->references, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    for (u32 k = 0; k < h->size; ++k) {
        free(h->items[k].format.device);
        drop(h->items[k].sink);
    }
    free(h->items);
    free(h);
    return 0;
}
static u32 holder_query(void *self, const void *id, void **out) {
    Holder *h = self;
    if (!out) return POINTER;
    *out = NULL;
    if (!id || (!same(id, id_unknown) && !same(id, h->table == ole_holder_table ? id_ole_holder : id_data_holder)))
        return NO_INTERFACE;
    holder_retain(self);
    *out = self;
    return 0;
}
static u32 holder_add(Holder *h, const Format *format, u32 flags, void *sink, u32 *cookie) {
    if (!cookie) return POINTER;
    *cookie = 0;
    if (!sink) return BAD_ARG;
    u32 k = 0;
    while (k < h->size && h->items[k].sink) ++k;
    if (k == h->size) {
        Connection *more = realloc(h->items, (h->size + 8) * sizeof *more);
        if (!more) return NOMEM;
        __builtin_memset(more + h->size, 0, 8 * sizeof *more);
        h->items = more;
        h->size += 8;
    }
    Connection c = {.flags = flags, .cookie = k + 1};
    if (format) {
        c.format = *format;
        if (format->device && !(c.format.device = copy_device(format->device))) return NOMEM;
    }
    if (!(c.sink = query(sink, id_sink))) {
        free(c.format.device);
        return NO_INTERFACE;
    }
    h->items[k] = c;
    *cookie = c.cookie;
    return 0;
}
static u32 holder_unadvise(void *self, u32 cookie) {
    Holder *h = self;
    if (!cookie || cookie > h->size || !h->items[cookie - 1].sink) return NO_CONNECTION;
    Connection gone = h->items[cookie - 1];
    h->items[cookie - 1] = (Connection){0};
    free(gone.format.device);
    drop(gone.sink);
    return 0;
}
static u32 holder_enum(void *self, void **out) {
    Holder *h = self;
    if (!out) return POINTER;
    *out = NULL;
    return make_list(id_enum_connections, h->items, h->size, out);
}
static u32 ole_advise(void *self, void *sink, u32 *cookie) { return holder_add(self, NULL, 0, sink, cookie); }
static u32 tell(Holder *h, int method, void *argument) {
    holder_retain(h);
    for (u32 k = 0; k < h->size; ++k) {
        void *sink = h->items[k].sink;
        if (!sink) continue;
        retain(sink);
        METHOD(sink, method, void *)(sink, argument);
        drop(sink);
    }
    holder_release(h);
    return 0;
}
static u32 send_rename(void *self, void *moniker) { return tell(self, 5, moniker); }
static u32 send_save(void *self) { return tell(self, 6, NULL); }
static u32 send_close(void *self) { return tell(self, 7, NULL); }

enum { NO_DATA = 1, PRIME_FIRST = 2, ONLY_ONCE = 4, DATA_ON_STOP = 0x40 };
static void send_data(void *object, Connection *c, u32 flags) {
    Medium medium = {0};
    // Without the data the sink learns only the format.
    if (object && (!(c->flags & NO_DATA) || (flags & c->flags & DATA_ON_STOP)))
        if ((int)METHOD(object, 3, const Format *, Medium *)(object, &c->format, &medium) < 0) medium = (Medium){0};
    METHOD(c->sink, 3, const Format *, Medium *)(c->sink, &c->format, &medium);
    if (medium.medium) ReleaseStgMedium(&medium);
}
static u32 data_advise(void *self, void *object, const Format *format, u32 flags, void *sink, u32 *cookie) {
    if (!format) return BAD_ARG;
    u32 hr = holder_add(self, format, flags, sink, cookie);
    if (hr || !(flags & PRIME_FIRST) || !object) return hr;
    Connection c = {.format = *format, .flags = flags, .sink = query(sink, id_sink)};
    if (c.sink) send_data(object, &c, 0);
    drop(c.sink);
    if (flags & ONLY_ONCE) {
        holder_unadvise(self, *cookie);
        *cookie = 0;
    }
    return 0;
}
static u32 send_change(void *self, void *object, u32 reserved, u32 flags) {
    Holder *h = self;
    (void)reserved;
    holder_retain(h);
    for (u32 k = 0; k < h->size; ++k) {
        Connection c = h->items[k];
        if (!c.sink) continue;
        retain(c.sink);
        c.format.device = copy_device(c.format.device);
        if (c.flags & ONLY_ONCE) holder_unadvise(h, c.cookie);
        send_data(object, &c, flags);
        free(c.format.device);
        drop(c.sink);
    }
    holder_release(h);
    return 0;
}
static const void *const ole_holder_table[] = {holder_query, holder_retain, holder_release, ole_advise, holder_unadvise,
                                               holder_enum, send_rename, send_save, send_close};
static const void *const data_holder_table[] = {holder_query, holder_retain, holder_release, data_advise, holder_unadvise,
                                                holder_enum, send_change};
static u32 make_holder(const void *const *table, void **out) {
    if (!out) return BAD_ARG;
    Holder *h = *out = malloc(sizeof *h);
    if (!h) return NOMEM;
    *h = (Holder){table, 1, 0, NULL};
    return 0;
}
u32 WIN(CreateOleAdviseHolder, 4) CreateOleAdviseHolder(void **out) { return make_holder(ole_holder_table, out); }
u32 WIN(CreateDataAdviseHolder, 4) CreateDataAdviseHolder(void **out) { return make_holder(data_holder_table, out); }

// ---- storages ----
u32 WIN(ReadClassStg, 8) ReadClassStg(void *storage, void *class_id) {
    if (!class_id) return POINTER;
    __builtin_memset(class_id, 0, 16);
    if (!storage) return BAD_ARG;
    StorageInfo info = {0};
    u32 hr = METHOD(storage, 17, StorageInfo *, u32)(storage, &info, 1); // STATFLAG_NONAME
    if (!hr) __builtin_memcpy(class_id, info.class_id, 16);
    return hr;
}
u32 WIN(WriteClassStg, 8) WriteClassStg(void *storage, const void *class_id) {
    if (!storage || !class_id) return BAD_ARG;
    return METHOD(storage, 15, const void *)(storage, class_id);
}

// ---- OleDlg.dll. There is no dialog that lists the kinds of objects.
u32 WIN(OleUIInsertObjectW, 4) OleUIInsertObjectW(void *dialog) {
    return dialog ? 112 : 101; // OLEUI_ERR_DIALOGFAILURE, OLEUI_ERR_STRUCTURENULL
}
