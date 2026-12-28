// SPDX-License-Identifier: MIT
// What a container asks before it pastes or links: which object is in the
// data, which class a file has, whether a key belongs to the container.
// Exit code 0, or the number of the failed check.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct { W clipboard; void *device; U aspect; int index; U medium; } Format;
typedef struct { U medium; void *data, *release; } Medium;
typedef struct { uint8_t flags, padding; W key, command; } Accelerator;
typedef struct { uintptr_t window; U message; uintptr_t w, l; U time; int x, y; } Message;
typedef struct { U bytes; int documents; uintptr_t window, keys; U count; } FrameInfo;
#define API __declspec(dllimport)
API void ExitProcess(U);
API U RegisterClipboardFormatW(const W *);
API uintptr_t CreateAcceleratorTableW(const Accelerator *, int);
API int DestroyAcceleratorTable(uintptr_t);
API U OleInitialize(void *);
API void OleUninitialize(void);
API U CoRegisterClassObject(const void *, void *, U, U, U *);
API U CoRevokeClassObject(U);
API U CreateStreamOnHGlobal(void *, int, void **);
API U OleQueryCreateFromData(void *);
API U OleQueryLinkFromData(void *);
API U OleCreateFromData(void *, const void *, U, const Format *, void *, void *, void **);
API U OleCreateLinkFromData(void *, const void *, U, const Format *, void *, void *, void **);
API U OleCreateFromFile(const void *, const W *, const void *, U, const Format *, void *, void *, void **);
API U OleCreateLinkToFile(const W *, const void *, U, const Format *, void *, void *, void **);
API U GetClassFile(const W *, void *);
API U CoGetObject(const W *, void *, const void *, void **);
API U BindMoniker(void *, U, const void *, void **);
API int IsAccelerator(uintptr_t, int, const Message *, W *);
API U OleTranslateAccelerator(void *, const FrameInfo *, const Message *);
API U CoFileTimeNow(int64_t *);
API int CoIsOle1Class(const void *);
API U CoMarshalHresult(void *, U);
API U CoUnmarshalHresult(void *, U *);
API U OleCreateDefaultHandler(const void *, void *, const void *, void **);
API U OleSetMenuDescriptor(uintptr_t, uintptr_t, uintptr_t, void *, void *);
#define CALL(o, slot, ...) ((U (*)(void *, ##__VA_ARGS__))(*(void ***)(o))[slot])
#define CHECK(code, what) do { if (!(what)) ExitProcess(code); } while (0)
#define SHARED(first) {first, 0, 0xc0, 0x46000000}
static const U unknown[4] = SHARED(0), factory_id[4] = SHARED(1), persist_id[4] = SHARED(0x10a),
               own_class[4] = {0x5b0f7a12, 0x4a214c1e, 0x6d3c2ab1, 0x19e0d47f};
static int same(const U *a, const U *b) { return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3]; }
static U one(void *o) { return (void)o, 1; }
static U none(void *o) { return (void)o, 0x80004001u; }

// The object: it notes whether it was loaded.
static U loaded;
static U object_find(void *o, const U *id, void **out) {
    *out = same(id, unknown) || same(id, persist_id) ? o : 0;
    return *out ? 0u : 0x80004002u;
}
static U load(void *o, void *storage) { return (void)o, loaded += storage != 0, 0u; }
static void *const object_table[] = {object_find, one, one, none, none, none, load, none, none, none};
static void *const *object = object_table;
static U class_find(void *o, const U *id, void **out) {
    *out = same(id, unknown) || same(id, factory_id) ? o : 0;
    return *out ? 0u : 0x80004002u;
}
static U create(void *o, void *outer, const U *id, void **out) { return (void)o, (void)outer, object_find(&object, id, out); }
static U hold(void *o, int on) { return (void)o, (void)on, 0; }
static void *const class_table[] = {class_find, one, one, create, hold};
static void *const *factory = class_table;

// A storage that keeps its class.
typedef struct { W *name; U kind; uint64_t size, times[3]; U mode, locks, class_id[4], state, reserved; } StorageStatus;
static U stored[4];
static U store_status(void *o, StorageStatus *out, U flags) {
    *out = (StorageStatus){.kind = flags, .class_id = {stored[0], stored[1], stored[2], stored[3]}};
    return (void)o, 0u;
}
static void *const store_table[] = {class_find, one, one, none, none, none, none, none, none, none, none, none,
                                    none, none, none, none, none, store_status};
static void *const *store = store_table;

// The data object has one format and writes its class into a given storage.
static Format has;
static U data_here(void *o, const Format *f, Medium *m) {
    (void)o;
    if (f->clipboard != has.clipboard || !(f->medium & has.medium) || m->medium != 8 || m->data != &store) return 0x80040064u;
    for (int i = 0; i < 4; ++i) stored[i] = own_class[i];
    return 0;
}
static U data_get(void *o, const Format *f, Medium *m) { return (void)o, (void)f, (void)m, 0x80040064u; }
static U data_query(void *o, const Format *f) {
    return (void)o, f->clipboard == has.clipboard && f->medium & has.medium && f->aspect == 1 && f->index == -1 ? 0 : 0x80040064u;
}
static void *const data_table[] = {class_find, one, one, data_get, data_here, data_query};
static void *const *data = data_table;
static void offer(U clipboard, U medium) { has = (Format){(W)clipboard, 0, 1, -1, medium}; }

static U taken;
static U translate(void *o, const Message *m, U command) { return (void)o, (void)m, taken = command & 0xffff, 0u; }
static void *const frame_table[] = {class_find, one, one, none, none, none, none, none, none, none, none, none, none, none, translate};
static void *const *frame = frame_table;

void mainCRTStartup(void) {
    void *out = &out, *stream;
    U cookie = 0, id[4], value = 0;
    CHECK(1, !(OleInitialize(0) >> 31) && !CoRegisterClassObject(own_class, &factory, 1, 1, &cookie));

    offer(13, 1); // text
    CHECK(10, OleQueryCreateFromData(&data) == 1 && OleQueryLinkFromData(&data) == 1);
    CHECK(11, OleCreateFromData(&data, unknown, 0, 0, 0, &store, &out) == 0x80040064 && !out);
    offer(8, 1); // a picture
    CHECK(12, OleQueryCreateFromData(&data) == 0x40001 && OleQueryLinkFromData(&data) == 1);
    offer(RegisterClipboardFormatW(L"FileNameW"), 1);
    CHECK(13, !OleQueryCreateFromData(&data) && !OleQueryLinkFromData(&data));
    offer(RegisterClipboardFormatW(L"Link Source"), 4);
    CHECK(14, OleQueryCreateFromData(&data) == 1 && !OleQueryLinkFromData(&data));
    CHECK(15, OleCreateLinkFromData(&data, unknown, 0, 0, 0, &store, &out) == 0x80040064 && !out);
    offer(RegisterClipboardFormatW(L"Embed Source"), 8);
    CHECK(16, !OleQueryCreateFromData(&data) && !OleCreateFromData(&data, unknown, 0, 0, 0, &store, &out));
    CHECK(17, out == (void *)&object && loaded == 1);
    CHECK(18, OleQueryCreateFromData(0) == 0x80070057 && OleCreateFromData(&data, unknown, 0, 0, 0, &store, 0) == 0x80004003);

    CHECK(20, GetClassFile(L"C:\\Users\\Public\\no such file.doc", id) == 0x800401ea);
    CHECK(21, GetClassFile(L"C:\\Windows\\System32\\kernel32.dll", id) == 0x800401e6 && !id[0]);
    CHECK(22, OleCreateFromFile(id, L"C:\\Windows\\System32\\kernel32.dll", unknown, 0, 0, 0, &store, &out) == 0x800401e6 && !out);
    CHECK(23, OleCreateLinkToFile(0, unknown, 0, 0, 0, &store, &out) == 0x80070057 && !out);
    CHECK(24, CoGetObject(L"no name", 0, unknown, &out) >> 31 && !out && BindMoniker(0, 0, unknown, &out) == 0x80070057);

    const Accelerator keys[] = {{1, 0, 0x70, 7}, {1 | 8, 0, 'S', 8}, {0, 0, '#', 9}};
    uintptr_t table = CreateAcceleratorTableW(keys, 3);
    Message m = {0, 0x100, 0x70, 0, 0, 0, 0};
    FrameInfo info = {sizeof info, 0, 0, table, 3};
    W command = 1;
    CHECK(30, table && IsAccelerator(table, 3, &m, &command) == 1 && command == 7);
    CHECK(31, !OleTranslateAccelerator(&frame, &info, &m) && taken == 7);
    m.w = 'S'; // without Ctrl
    CHECK(32, !IsAccelerator(table, 3, &m, &command) && !command && OleTranslateAccelerator(&frame, &info, &m) == 1);
    m.message = 0x102, m.w = '#';
    CHECK(33, IsAccelerator(table, 3, &m, &command) == 1 && command == 9 && !IsAccelerator(table, 2, &m, 0));
    CHECK(34, DestroyAcceleratorTable(table) && !IsAccelerator(table, 3, &m, 0));

    int64_t now = 0;
    CHECK(40, !CoFileTimeNow(&now) && now > 133000000000000000 && !CoIsOle1Class(own_class));
    CHECK(41, !CreateStreamOnHGlobal(0, 1, &stream) && !CoMarshalHresult(stream, 0x80041234));
    CHECK(42, CoUnmarshalHresult(stream, &value) >> 31);
    CHECK(43, !CALL(stream, 5, int64_t, U, uint64_t *)(stream, 0, 0, 0) && !CoUnmarshalHresult(stream, &value) && value == 0x80041234);
    CHECK(44, OleCreateDefaultHandler(own_class, 0, unknown, &out) >> 31 && !out && !OleSetMenuDescriptor(0, 0, 0, 0, 0));
    CALL(stream, 2)(stream);
    CoRevokeClassObject(cookie);
    OleUninitialize();
    ExitProcess(0);
}
