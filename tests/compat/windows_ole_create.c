// SPDX-License-Identifier: MIT
// OLE objects are made, saved into a storage and loaded from it again. The
// class lives in this program, its objects write down the order of the calls.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct { W clipboard; void *device; U aspect; int index; U medium; } Format;
#define API __declspec(dllimport)
API void ExitProcess(U);
API U GetLastError(void);
API void *GetModuleHandleW(const W *);
API int SetFileShortNameW(void *, const W *);
API U OleInitialize(void *);
API void OleUninitialize(void);
API U CoRegisterClassObject(const void *, void *, U, U, U *);
API U CoRevokeClassObject(U);
API U ReadClassStg(void *, void *);
API U WriteClassStg(void *, const void *);
API U CreateItemMoniker(const W *, const W *, void **);
API U OleCreate(const void *, const void *, U, const Format *, void *, void *, void **);
API U OleCreateLink(void *, const void *, U, const Format *, void *, void *, void **);
API U OleCreateLinkEx(void *, const void *, U, U, U, const U *, const Format *, void *, U *, void *, void *, void **);
API U OleLoad(void *, const void *, void *, void **);
API U OleSave(void *, void *, int);
#define CALL(o, slot, ...) ((U (*)(void *, ##__VA_ARGS__))(*(void ***)(o))[slot])
#define CHECK(code, what) do { if (!(what)) ExitProcess(code); } while (0)
#define SHARED(first) {first, 0, 0xc0, 0x46000000}
static const U unknown[4] = SHARED(0), factory_id[4] = SHARED(1), persist_id[4] = SHARED(0x10a),
               object_id[4] = SHARED(0x112), link_id[4] = SHARED(0x11d), cache_id[4] = SHARED(0x11e),
               link_class[4] = SHARED(0x300), nobody[4] = {0x77777777, 1, 2, 3},
               own_class[4] = {0x5b0f7a11, 0x4a214c1e, 0x6d3c2ab1, 0x19e0d47f};
static int same(const U *a, const U *b) { return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3]; }

// One letter for each call: i InitNew, l Load, w Save, s site, n name, k source of a link, c cache.
static char calls[32];
static U count, live, misc, refuse;
static void note(char c) { if (count < sizeof calls - 1) calls[count++] = c; calls[count] = 0; }
static int wrote(const char *want) {
    U i = 0;
    while (want[i] && want[i] == calls[i]) ++i;
    int equal = want[i] == calls[i];
    count = 0;
    calls[0] = 0;
    return equal;
}
static U none(void) { return 0x80004001; }
static U find(void *, const U *, void **);
static U retain(void *o) { return (void)o, ++live; }
static U release(void *o) { return (void)o, --live; }
static U class_of(void *o, U *id) { return (void)o, id[0] = own_class[0], id[1] = own_class[1], id[2] = own_class[2], id[3] = own_class[3], 0u; }
static U fresh(void *o, void *storage) { return (void)o, note(storage ? 'i' : '?'), refuse; }
static U load(void *o, void *storage) { return (void)o, note(storage ? 'l' : '?'), refuse; }
static U save(void *o, void *storage, int as) { return (void)o, note(storage && as == 1 ? 'w' : '?'), refuse; }
static U site(void *o, void *client) { return (void)o, note(client ? 's' : '?'), 0; }
static U named(void *o, U which, void *name) { return (void)o, note(which == 2 && name ? 'n' : '?'), 0; }
static U status(void *o, U aspect, U *out) { return (void)o, *out = aspect == 1 ? misc : 0, 0u; }
static U source(void *o, void *name, void *id) { return (void)o, note(name && !id ? 'k' : '?'), 0; }
static U cache(void *o, const Format *f, U when, U *cookie) {
    return (void)o, note(f->aspect == 1 && when == 2 ? 'c' : '?'), *cookie = 1, 0u;
}
static void *const persist_table[] = {find, retain, release, class_of, none, fresh, load, save, none, none};
static void *const object_table[] = {find, retain, release, site, none, none, none, named, none, none, none, none,
                                     none, none, none, none, none, none, none, none, none, none, status, none};
static void *const link_table[] = {find, retain, release, none, none, source, none, none, none, none, none, none, none, none};
static void *const cache_table[] = {find, retain, release, cache, none, none, none, none};
static void *const *persist = persist_table, *const *object = object_table, *const *link = link_table,
                   *const *cached = cache_table;
static U find(void *o, const U *id, void **out) {
    (void)o;
    *out = same(id, persist_id) ? (void *)&persist : same(id, object_id) || same(id, unknown) ? (void *)&object
         : same(id, link_id) ? (void *)&link : same(id, cache_id) ? (void *)&cached : 0;
    return *out ? ++live, 0u : 0x80004002u;
}

static U class_find(void *o, const U *id, void **out) {
    *out = same(id, unknown) || same(id, factory_id) ? o : 0;
    return *out ? 0u : 0x80004002u;
}
static U one(void *o) { return (void)o, 1; }
static U create(void *o, void *outer, const U *id, void **out) { return (void)o, (void)outer, find(0, id, out); }
static U hold(void *o, int on) { return (void)o, (void)on, 0; }
static void *const class_table[] = {class_find, one, one, create, hold};
static void *const *factory = class_table;

// A storage that only keeps its class. Files are the business of other tests.
static U stored[4], commits;
static U commit(void *o, U flags) { return (void)o, (void)flags, ++commits, 0u; }
static U set_class(void *o, const U *id) { return (void)o, stored[0] = id[0], stored[1] = id[1], stored[2] = id[2], stored[3] = id[3], 0u; }
typedef struct { W *name; U kind; uint64_t size, times[3]; U mode, locks, class_id[4], state, reserved; } StorageStatus;
static U store_status(void *o, StorageStatus *out, U flags) {
    if (flags != 1) return 0x80030001u;
    *out = (StorageStatus){.kind = 1, .class_id = {stored[0], stored[1], stored[2], stored[3]}};
    return (void)o, 0u;
}
static void *const store_table[] = {class_find, one, one, none, none, none, none, none, none, commit, none, none,
                                    none, none, none, set_class, none, store_status};
static void *const *store = store_table;

static void *item;
static U client_name(void *o, U assign, U which, void **out) {
    (void)o;
    if (assign != 1 || which != 2) return *out = 0, 0x80004005u;
    CALL(item, 1)(item);
    return *out = item, 0u;
}
static U client_find(void *o, const U *id, void **out) { return (void)o, (void)id, *out = 0, 0x80004002u; }
static void *const client_table[] = {client_find, one, one, none, client_name, none, none, none, none};
static void *const *client = client_table;

void mainCRTStartup(void) {
    static const W dot[] = {'!', 0}, name[] = {'a', 0};
    void *storage = &store, *out;
    U cookie[2], id[4];
    CHECK(1, !(OleInitialize(0) >> 31));
    CHECK(2, !CoRegisterClassObject(own_class, &factory, 1, 1, cookie));
    CHECK(4, !CreateItemMoniker(dot, name, &item));

    // New: the storage first, then the site, unless the object wants it the other way round.
    CHECK(10, !OleCreate(own_class, object_id, 0, 0, &client, storage, &out) && out == (void *)&object && live == 1);
    CHECK(11, wrote("is"));
    CALL(out, 2)(out);
    misc = 0x20000;
    CHECK(12, !OleCreate(own_class, object_id, 1, 0, &client, storage, &out) && live == 1 && wrote("sic"));
    CALL(out, 2)(out);
    misc = 0;
    CHECK(13, OleCreate(own_class, object_id, 2, 0, &client, storage, &out) == 0x80070057 && !out && !live);
    CHECK(14, OleCreate(own_class, factory_id, 0, 0, 0, storage, &out) == 0x80004002 && !out && !live && wrote("i"));
    CHECK(15, OleCreate(nobody, object_id, 0, 0, 0, storage, &out) == 0x80040154 && !out);

    // Saved with its class, loaded again with site and name.
    CHECK(20, !OleSave(&persist, storage, 1) && wrote("w"));
    CHECK(21, !ReadClassStg(storage, id) && same(id, own_class));
    CHECK(22, !OleLoad(storage, object_id, &client, &out) && out == (void *)&object && live == 1 && wrote("lsn"));
    CALL(out, 2)(out);
    CHECK(23, !OleLoad(storage, persist_id, 0, &out) && out == (void *)&persist && live == 1 && wrote("l"));
    CALL(out, 2)(out);
    refuse = 0x80030005;
    CHECK(24, OleLoad(storage, object_id, &client, &out) == 0x80030005 && !out && !live && wrote("l"));
    CHECK(25, OleSave(&persist, storage, 1) == 0x80030005 && wrote("w"));
    refuse = 0;
    CHECK(26, !WriteClassStg(storage, nobody) && OleLoad(storage, object_id, 0, &out) == 0x80040154 && !out);
    CHECK(27, OleLoad(0, object_id, 0, &out) == 0x80070057 && OleLoad(storage, object_id, 0, 0) == 0x80004003);

    // Links are made by the class for links, which gets the name of the source.
    CHECK(30, OleCreateLink(0, object_id, 0, 0, 0, storage, &out) == 0x80070057 && !out);
    CHECK(31, OleCreateLink(item, object_id, 0, 0, 0, storage, &out) == 0x80040154 && !out);
    CHECK(32, !CoRegisterClassObject(link_class, &factory, 1, 1, cookie + 1));
    CHECK(33, !OleCreateLink(item, object_id, 0, 0, &client, storage, &out) && live == 1 && wrote("isk"));
    CALL(out, 2)(out);
    CHECK(34, !OleCreateLinkEx(item, link_id, 0, 1, 0, 0, 0, 0, 0, &client, storage, &out) && out == (void *)&link &&
              live == 1 && wrote("iskc"));
    CALL(out, 2)(out);
    CHECK(35, !live && !CoRevokeClassObject(cookie[0]) && !CoRevokeClassObject(cookie[1]));

    CHECK(40, !SetFileShortNameW((void *)(intptr_t)-1, name) && GetLastError() == 6);
    CALL(item, 2)(item);
    CHECK(41, commits == 1);
    OleUninitialize();
    ExitProcess(0);
}
