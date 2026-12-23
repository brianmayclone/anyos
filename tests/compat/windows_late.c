// SPDX-License-Identifier: MIT
// An object which answers IDispatch through the type library in its own
// program. late64.exe calls it directly and lets late32.exe call it from
// another process; late32.exe /own does the first part for Win32.
#include <stdint.h>
#include <stddef.h>

typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define CALL __stdcall
#define API __declspec(dllimport) CALL
typedef struct {
    W type, pad[3];
    union { int32_t number; void *pointer; W *text; uint64_t bits; struct { void *a, *b; } size; };
} Variant;
typedef struct { Variant *args; int32_t *named; U count, names; } Params;
typedef struct { W code, reserved; W *source, *text, *help; U context; void *unused, *fill; U status; } Error;
typedef struct Obj Obj;
struct Obj {
    const struct VTable {
        U (CALL *query)(Obj *, const void *, Obj **);
        U (CALL *add)(Obj *);
        U (CALL *release)(Obj *);
        U (CALL *count)(Obj *, U *);
        U (CALL *info)(Obj *, U, U, void **);
        U (CALL *names)(Obj *, const void *, const W **, U, U, int32_t *);
        U (CALL *invoke)(Obj *, int32_t, const void *, U, W, Params *, Variant *, Error *, U *);
        U (CALL *title)(Obj *, W **);
        U (CALL *join)(Obj *, const W *, int32_t, U, W **);
        U (CALL *bump)(Obj *, int32_t *);
        U (CALL *fail)(Obj *);
        U (CALL *self)(Obj *, Obj **);
    } *v;
};
typedef struct Type { void *const *v; } Type;
typedef struct Rot { void *const *v; } Rot;

API __declspec(noreturn) void ExitProcess(U);
API const W *GetCommandLineW(void);
API U GetModuleFileNameW(H, W *, U);
API U CoInitializeEx(void *, U);
API void CoUninitialize(void);
API U GetRunningObjectTable(U, Rot **);
API U CreateItemMoniker(const W *, const W *, Obj **);
API U LoadTypeLib(const W *, Type **);
API W *SysAllocString(const W *);
API void SysFreeString(W *);

static const U unknown_id[4] = {0, 0, 0xc0, 0x46000000}, dispatch_id[4] = {0x20400, 0, 0xc0, 0x46000000};
static const U none[4], absent[4] = {1, 2, 3, 4};

static int same(const void *a, const void *b, U n) {
    for (U i = 0; i < n; ++i) if (((const uint8_t *)a)[i] != ((const uint8_t *)b)[i]) return 0;
    return 1;
}
static U name(Obj *o, const W *text, int32_t *id) { return o->v->names(o, none, &text, 1, 0x409, id); }
static U call(Obj *o, int32_t id, W kind, Variant *args, U count, Variant *out, Error *error) {
    Params params = {args, NULL, count, 0};
    U bad = 0;
    return o->v->invoke(o, id, none, 0x409, kind, &params, out, error, &bad);
}
static int is(Variant *v, const W *text, U units) {
    int ok = v->type == 8 && v->text && same(v->text, text, units * 2 + 2);
    if (v->type == 8) SysFreeString(v->text);
    *v = (Variant){0};
    return ok;
}

static U exercise(Obj *o, int remote) {
    int32_t id = 7;
    Variant out = {0};
    if (name(o, L"tITLE", &id) || id != 1) return 40;
    if (call(o, id, 2, NULL, 0, &out, NULL) || !is(&out, L"anyOS", 5)) return 41;
    if (name(o, L"Absent", &id) != 0x80020006u || id != -1) return 42;
    if (name(o, L"Join", &id) || id != 2) return 43;
    // Arguments are passed last to first. The number may be a string.
    W *left = SysAllocString(L"ab"), *seven = SysAllocString(L"7");
    Variant args[3] = {{.type = 3, .number = 2}, {.type = 3, .number = 7}, {.type = 8, .text = left}};
    U hr = call(o, 2, 1, args, 3, &out, NULL);
    if (hr || !is(&out, L"ab7/2", 5)) return 44;
    args[1] = (Variant){.type = 8, .text = seven};
    if (call(o, 2, 1, args, 3, &out, NULL) || !is(&out, L"ab7/2", 5)) return 45;
    if (call(o, 2, 1, args, 2, &out, NULL) != 0x8002000eu) return 46;
    SysFreeString(left);
    SysFreeString(seven);
    int32_t value = 41;
    Variant ref = {.type = 0x4003, .pointer = &value};
    if (call(o, 3, 1, &ref, 1, NULL, NULL) || value != 42) return 47;
    Error error = {0};
    if (call(o, 4, 1, NULL, 0, NULL, &error) != 0x80020009u || error.status != 0x80070005u) return 48;
    if (call(o, 99, 1, NULL, 0, NULL, NULL) != 0x80020003u) return 49;
    // Interface pointers stay inside the process.
    hr = call(o, 5, 2, NULL, 0, &out, NULL);
    if (remote) return hr >> 31 && !out.type ? 0 : 50;
    if (hr || out.type != 9 || out.pointer != o) return 51;
    o->v->release(o);
    return 0;
}

static Type *type;
static U refs = 1;
static U CALL query(Obj *o, const void *id, Obj **out) {
    *out = same(id, unknown_id, 16) || same(id, dispatch_id, 16) ? o : NULL;
    return *out ? ++refs, 0 : 0x80004002u;
}
static U CALL add(Obj *o) { return (void)o, ++refs; }
static U CALL release(Obj *o) { return (void)o, --refs; }
static U CALL no_count(Obj *o, U *n) { return (void)o, *n = 1, 0; }
static U CALL no_info(Obj *o, U i, U l, void **out) { return (void)o, (void)i, (void)l, *out = NULL, 0x80004001u; }
static U CALL names(Obj *o, const void *id, const W **text, U n, U locale, int32_t *ids) {
    (void)o, (void)id, (void)locale;
    return ((U (CALL *)(Type *, const W **, U, int32_t *))type->v[10])(type, text, n, ids);
}
static U CALL invoke(Obj *o, int32_t id, const void *iid, U locale, W kind, Params *p, Variant *out, Error *e, U *bad) {
    (void)iid, (void)locale;
    return ((U (CALL *)(Type *, Obj *, int32_t, W, Params *, Variant *, Error *, U *))type->v[11])(
        type, o, id, kind, p, out, e, bad);
}
static U CALL title(Obj *o, W **out) { return (void)o, *out = SysAllocString(L"anyOS"), 0; }
static U CALL join(Obj *o, const W *a, int32_t b, U shade, W **out) {
    W text[6] = {a[0], a[1], (W)('0' + b), '/', (W)('0' + shade)};
    return (void)o, *out = SysAllocString(text), 0;
}
static U CALL bump(Obj *o, int32_t *value) { return (void)o, ++*value, 0; }
static U CALL fail(Obj *o) { return (void)o, 0x80070005u; }
static U CALL self(Obj *o, Obj **out) { return ++refs, *out = o, 0; }
static const struct VTable methods = {query, add, release, no_count, no_info, names, invoke,
                                      title, join, bump, fail, self};
static Obj server = {&methods};

static U own(void) {
    // IHeir from windows_late.idl. Its first methods belong to IBase.
    static const uint8_t heir[16] = {0x42, 0x7a, 0x10, 0x5e, 0x1c, 0x93, 0x4b, 0x4d,
                                     0x8f, 0x20, 0x6d, 0x51, 0x0a, 0x7e, 0xc3, 0x02};
    W path[260];
    Type *library = NULL, *missing = NULL;
    if (!GetModuleFileNameW(0, path, 260)) return 20;
    if (LoadTypeLib(L"C:\\Windows\\absent.tlb", &missing) != 0x80029c4au || missing) return 21;
    if (LoadTypeLib(path, &library) || !library) return 22;
    U (CALL *find)(Type *, const void *, Type **) = (U (CALL *)(Type *, const void *, Type **))library->v[6];
    if (find(library, absent, &missing) != 0x8002802bu || missing) return 23;
    if (find(library, heir, &type) || !type) return 24;
    ((U (CALL *)(Type *))library->v[2])(library);
    U status = exercise(&server, 0);
    return status ? status : refs == 1 ? 0 : 25;
}
static U rot_get(Rot *rot, Obj *item, Obj **out) {
    return ((U (CALL *)(Rot *, Obj *, Obj **))rot->v[6])(rot, item, out);
}

#ifndef _WIN64
static U run(Rot *rot, Obj *item) {
    const W *p = GetCommandLineW();
    while (*p && *p != '/') ++p;
    if (*p) return own();
    Obj *object = NULL, *dispatch = NULL;
    if (rot_get(rot, item, &object) || !object) return 30;
    if (object->v->query(object, dispatch_id, &dispatch) || !dispatch) return 31;
    U status = exercise(dispatch, 1);
    dispatch->v->release(dispatch);
    object->v->release(object);
    return status;
}
#else
API U PeekMessageW(void *, H, U, U, U);
API intptr_t DispatchMessageW(void *);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);

static U client(W *line) {
    struct { H process, thread; U pid, tid; } pi;
    H startup[13] = {104}, msg[8];
    if (!CreateProcessW(L"C:\\Setup\\late32.exe", line, NULL, NULL, 0, 0, NULL, NULL, startup, &pi)) return 10;
    for (U i = 0; i < 4000; ++i) {
        while (PeekMessageW(msg, 0, 0, 0, 1)) DispatchMessageW(msg);
        U status = 11;
        if (WaitForSingleObject(pi.process, 5) == 0) return GetExitCodeProcess(pi.process, &status) ? status : 12;
    }
    return 13;
}
static U run(Rot *rot, Obj *item) {
    static W remote[] = L"C:\\Setup\\late32.exe", local[] = L"C:\\Setup\\late32.exe /own";
    Obj *unused = NULL;
    U key = 0, status = own();
    if (status) return status;
    if (((U (CALL *)(Rot *, U, Obj *, Obj *, U *))rot->v[3])(rot, 1, &server, item, &key)) return 14;
    status = client(remote);
    ((U (CALL *)(Rot *, U))rot->v[4])(rot, key);
    if (!status && !rot_get(rot, item, &unused)) status = 15;
    if (status) return 100 + status;
    status = client(local);
    return status ? 200 + status : 0;
}
#endif

void mainCRTStartup(void) {
    if (CoInitializeEx(NULL, 2) >> 31) ExitProcess(1);
    Rot *rot = NULL;
    Obj *item = NULL;
    U status = 2;
    if (!GetRunningObjectTable(0, &rot) && !CreateItemMoniker(L"!", L"WXE.Late2026", &item)) {
        status = run(rot, item);
        item->v->release(item);
    }
    CoUninitialize();
    ExitProcess(status);
}
