// SPDX-License-Identifier: MIT
// A process-private factory plus a bounded IStream to check OLE object lifetimes.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
typedef uint8_t B;
#define API __stdcall
#define IMPORT __declspec(dllimport) U API
IMPORT CoInitializeEx(void *, U);
IMPORT CoRegisterClassObject(const B *, void *, U, U, U *);
IMPORT CoRevokeClassObject(U);
IMPORT ReadClassStm(void *, B *);
IMPORT WriteClassStm(void *, const B *);
IMPORT OleSaveToStream(void *, void *);
IMPORT OleLoadFromStream(void *, const B *, void **);
__declspec(dllimport) void API CoUninitialize(void);
__declspec(dllimport) __declspec(noreturn) void API ExitProcess(U);

static const B cls[16] = {23,45,99}, iid[16] = {45};
static U refs, n, limit, saved, loaded, error;
static B data[17];
static U API add(void *obj) { (void)obj; return ++refs; }
static U API release(void *obj) { (void)obj; return --refs; }
static U API query(void *obj, const B *id, void **out) {
    *out = NULL;
    if ((id[0] != 1 && (id[0] != 9 || id[1] != 1)) || id[8] != 0xc0 || id[15] != 0x46)
        return 0x80004002;
    *out = obj;
    add(obj);
    return 0;
}
static U API read(void *s, B *dst, U count, U *got) {
    (void)s;
    *got = 0;
    while (*got < count && n < limit) dst[(*got)++] = data[n++];
    return *got == count ? 0 : 1;
}
static U API write(void *s, const B *src, U count, U *put) {
    (void)s;
    *put = 0;
    while (*put < count && n < limit) data[n++] = src[(*put)++];
    return 0;
}
static U API class_id(void *obj, B *out) {
    (void)obj;
    for (U i = 0; i < 16; ++i) out[i] = cls[i];
    return 0;
}
static U API save(void *obj, void *s, int clear) {
    (void)obj;
    U put;
    B value = 42;
    ++saved;
    return clear && !write(s, &value, 1, &put) && put == 1 ? 0 : 0x80004005;
}
static U API load(void *obj, void *s) {
    (void)obj;
    U got;
    B value;
    ++loaded;
    if (error) return error;
    return !read(s, &value, 1, &got) && value == 42 ? 0 : 0x80004005;
}
static const void *const stream_table[] = {NULL,NULL,NULL,read,write};
static const void *const persist_table[] = {query,add,release,class_id,NULL,load,save};
static const void *stream = stream_table, *persist = persist_table;
static U API create(void *obj, void *outer, const B *id, void **out) {
    (void)obj;
    if (outer || id[0] != iid[0]) return 0x80004002;
    *out = &persist;
    add(*out);
    return 0;
}
static const void *const factory_table[] = {query,add,release,create};
static const void *factory = factory_table;

typedef struct { const void *const *vt; } Moniker;
IMPORT MkParseDisplayNameEx(void *, const uint16_t *, U *, Moniker **);
IMPORT MkParseDisplayName(void *, const uint16_t *, U *, Moniker **);
IMPORT CreateFileMoniker(const uint16_t *, Moniker **);
IMPORT GetRunningObjectTable(U, Moniker **);
IMPORT CreateClassMoniker(const B *, Moniker **);
__declspec(dllimport) void API CoTaskMemFree(void *);
#define MK(o, slot, ...) ((U (API *)(Moniker *, ##__VA_ARGS__))(o)->vt[slot])
#ifdef _WIN64
IMPORT CoCreateInstance(const U *, void *, U, const U *, Moniker **);
static U test_imaging(void) {
    static const U clsid[] = {0xcacaf262,0x46159370,0x559f3ba1,0x0a4cda39};
    static const U imaging[] = {0xec5ec8a9,0x4314c395,0xd754779c,0x70ff35a9};
    static const U bgra[] = {0x6fddc324,0x4bfe4e03,0x773d85b1,0x0fc98d76};
    Moniker *f, *bitmap;
    if (CoCreateInstance(clsid,NULL,1,bgra,&f) != 0x80004002 || f ||
        CoCreateInstance(clsid,NULL,1,imaging,&f) || !f) return 89;
    U width, height;
    if (MK(f,17,U,U,const U *,U,Moniker **)(f,13,7,bgra,1,&bitmap) || MK(f,2)(f) ||
        MK(bitmap,3,U *,U *)(bitmap,&width,&height) || width != 13 || height != 7 ||
        MK(bitmap,2)(bitmap)) return 90;
    return 0;
}
#endif
IMPORT CreateBindCtx(U, Moniker **);
static U test_bind(void) {
    Moniker *ctx, *rot;
    U start = refs, opts[4] = {16};
    void *obj;
    if (CreateBindCtx(1, &ctx) != 0x80070057 || ctx || CreateBindCtx(0, &ctx) ||
        MK(ctx,7,U *)(ctx,opts) || opts[2] != 2 || MK(ctx,8,Moniker **)(ctx,&rot) || !rot)
        return 81;
    MK(rot,2)(rot);
    opts[3] = 45;
    if (MK(ctx,6,U *)(ctx,opts)) return 82;
    opts[3] = 0;
    if (MK(ctx,7,U *)(ctx,opts) || opts[3] != 45 ||
        MK(ctx,3,void *)(ctx,&persist) || MK(ctx,3,void *)(ctx,&persist) ||
        refs != start + 2 || MK(ctx,4,void *)(ctx,&persist) || refs != start + 1)
        return 83;
    if (MK(ctx,9,const uint16_t *,void *)(ctx,L"doc",&factory) ||
        MK(ctx,9,const uint16_t *,void *)(ctx,L"doc",&persist) ||
        MK(ctx,5)(ctx) || refs != start + 1 ||
        MK(ctx,10,const uint16_t *,void **)(ctx,L"doc",&obj) || obj != &persist ||
        refs != start + 2) return 84;
    release(obj);
    if (MK(ctx,12,const uint16_t *)(ctx,L"doc") || refs != start ||
        !MK(ctx,10,const uint16_t *,void **)(ctx,L"doc",&obj) || obj ||
        MK(ctx,3,void *)(ctx,&persist) || MK(ctx,2)(ctx) || refs != start) return 85;
    return 0;
}
static U test_running(void) {
    Moniker *a, *b, *rot;
    U before = refs, cookie;
    uint64_t stamp = 0x1122334455667788ull, actual = 0;
    void *obj;
    if (GetRunningObjectTable(1, &rot) != 0x80070057 || rot ||
        GetRunningObjectTable(0, &rot) || !rot ||
        CreateFileMoniker(L"C:\\Test.doc", &a) || CreateFileMoniker(L"c:\\TEST.DOC", &b) ||
        MK(rot,5,Moniker *)(rot,a) != 1) return 71;
    if (MK(rot,3,U,void *,Moniker *,U *)(rot,1,&persist,a,&cookie) || !cookie ||
        refs != before + 1 || MK(rot,5,Moniker *)(rot,b) ||
        MK(rot,6,Moniker *,void **)(rot,b,&obj) || obj != &persist || refs != before + 2)
        return 72;
    release(obj);
    if (MK(rot,7,U,void *)(rot,cookie,&stamp) ||
        MK(rot,8,Moniker *,void *)(rot,b,&actual) || actual != stamp ||
        MK(rot,4,U)(rot,cookie) || refs != before || MK(rot,5,Moniker *)(rot,a) != 1 ||
        MK(rot,6,Moniker *,void **)(rot,b,&obj) != 0x800401e3 || obj ||
        MK(a,2)(a) || MK(b,2)(b)) return 73;
    MK(rot,2)(rot);
    return 0;
}
static U test_monikers(void) {
    Moniker *a, *b;
    U type, used, ctx = 0;
    uint16_t *name;
    if (CreateClassMoniker(cls, &a) || !a || MK(a,22,U *)(a,&type) || type != 7 ||
        MK(a,20,void *,void *,uint16_t **)(a,&ctx,NULL,&name) || !name) return 11;
    if (MkParseDisplayName(&ctx, name, &used, &b) || used != 43 || !b ||
        MK(a,13,Moniker *)(a,b) || MK(b,2)(b) || MK(a,2)(a)) return 12;
    CoTaskMemFree(name);
    if (MkParseDisplayName(&ctx, L"clsid:bad", &used, &a) != 0x800401e4 || used || a)
        return 13;
    if (MkParseDisplayName(&ctx, L"C:\\Windows\\System32\\kernel32.dll", &used, &a) ||
        used != 32 || !a || MK(a,22,U *)(a,&type) || type != 2 ||
        CreateFileMoniker(L"c:\\WINDOWS\\system32\\KERNEL32.dll", &b) ||
        MK(a,13,Moniker *)(a,b) || MK(b,2)(b) || MK(a,2)(a)) return 14;
    if (MkParseDisplayName(&ctx, L"https://example.invalid", &used, &a) != 0x800401e4 ||
        used || a) return 15;
    if (MkParseDisplayNameEx(&ctx, L"https://example.invalid", &used, &a) || !a ||
        used != 23 || MK(a,22,U *)(a,&type) || type != 6 || MK(a,2)(a)) return 16;
    if (MkParseDisplayNameEx(&ctx, L"https://", &used, &a) != 0x800401e4 || used || a)
        return 17;
    return 0;
}

IMPORT SHGetFolderLocation(void *, U, void *, U, uint16_t **);
IMPORT SHGetSpecialFolderLocation(void *, U, uint16_t **);
IMPORT SHParseDisplayName(const uint16_t *, void *, uint16_t **, U, U *);
IMPORT SHGetPathFromIDListW(const uint16_t *, uint16_t *);
__declspec(dllimport) uint16_t *API ILCreateFromPathW(const uint16_t *);
__declspec(dllimport) void API ILFree(void *);
IMPORT GetCurrentProcessExplicitAppUserModelID(uint16_t **);
IMPORT SetCurrentProcessExplicitAppUserModelID(const uint16_t *);
static U test_items(void) {
    static const uint16_t path[] = L"C:\\Windows\\System32\\kernel32.dll";
    uint16_t *list, *copy, text[260];
    if (GetCurrentProcessExplicitAppUserModelID(&list) != 0x80004005 || list ||
        SetCurrentProcessExplicitAppUserModelID(L"WXE.Test") ||
        GetCurrentProcessExplicitAppUserModelID(&list) || !list ||
        SetCurrentProcessExplicitAppUserModelID(L"WXE.Other") ||
        GetCurrentProcessExplicitAppUserModelID(&copy) || !copy || copy == list ||
        list[4] != 'T' || list[8] || copy[4] != 'O' || copy[9]) return 91;
    CoTaskMemFree(list);
    CoTaskMemFree(copy);
    if (SHGetFolderLocation(NULL,36,NULL,1,&list) != 0x80070057 || list ||
        SHGetSpecialFolderLocation(NULL,0,&list) || !list || *list) return 86;
    ILFree(list);
    if (SHGetSpecialFolderLocation(NULL,36,&list) || !SHGetPathFromIDListW(list,text))
        return 87;
    for (U i = 0; i < sizeof L"C:\\Windows" / 2; ++i)
        if (text[i] != L"C:\\Windows"[i]) return 88;
    CoTaskMemFree(list);
    U attrs;
    if (SHParseDisplayName(path, NULL, &list, 0x60000000, &attrs) || !list ||
        attrs != 0x40000000 || !SHGetPathFromIDListW(list, text)) return 18;
    for (U i = 0; i < sizeof(path)/sizeof(*path); ++i)
        if (path[i] != text[i]) return 19;
    list[0] = 3;
    if (SHGetPathFromIDListW(list, text) || *text) return 20;
    CoTaskMemFree(list);
    list = ILCreateFromPathW(path);
    if (!list || !SHGetPathFromIDListW(list, text)) return 21;
    ILFree(list);
    if (SHParseDisplayName(L"C:\\Windows", NULL, &list, 0x20000000, &attrs) ||
        !list || attrs != 0x20000000) return 22;
    ILFree(list);
    if (!SHParseDisplayName(L"C:\\Windows\\..\\missing", NULL, &list, 0, &attrs) ||
        list || attrs) return 23;
    return 0;
}

IMPORT CoIncrementMTAUsage(void **);
IMPORT CoDecrementMTAUsage(void *);
IMPORT CoGetApartmentType(int *, int *);
__declspec(dllimport) void *API CreateThread(void *, uintptr_t, U (API *)(void *), void *, U, U *);
IMPORT WaitForSingleObject(void *, U);
IMPORT GetExitCodeThread(void *, U *);
IMPORT CloseHandle(void *);

static U API drop_mta(void *cookie) {
    int type, qualifier;
    if (CoGetApartmentType(&type, &qualifier) || type != 1 || qualifier != 1) return 1;
    return CoDecrementMTAUsage(cookie);
}

static U test_mta(void) {
    void *first = NULL, *second = NULL;
    int type, q;
    if (!CoIncrementMTAUsage(NULL) || !CoDecrementMTAUsage(NULL)) return 51;
    if (CoIncrementMTAUsage(&first) || !first || CoIncrementMTAUsage(&second) ||
        !second || second == first) return 52;
    if (CoGetApartmentType(&type, &q) || type != 1 || q != 1) return 53;
    if (CoDecrementMTAUsage(first) || !CoDecrementMTAUsage(first)) return 54;
    if (CoInitializeEx(NULL, 2) || CoGetApartmentType(&type, &q) || type != 3 || q) return 55;
    void *other = NULL;
    if (CoIncrementMTAUsage(&other) || other == first || !CoDecrementMTAUsage(first) ||
        CoGetApartmentType(&type, &q) || type != 3 || q) return 56;
    void *worker = CreateThread(NULL, 0, drop_mta, second, 0, NULL);
    U code;
    if (!worker || WaitForSingleObject(worker, 5000) || !GetExitCodeThread(worker, &code) ||
        code || !CloseHandle(worker) || !CoDecrementMTAUsage(second)) return 57;
    CoUninitialize();
    if (CoGetApartmentType(&type, &q) || type != 1 || q != 1) return 58;
    if (CoInitializeEx(NULL, 0) || CoDecrementMTAUsage(other) ||
        CoGetApartmentType(&type, &q) || type != 1 || q) return 59;
    CoUninitialize();
    if (CoGetApartmentType(&type, &q) != 0x800401f0) return 60;
    return 0;
}

static U test(void) {
    U mta = test_mta();
    if (mta) return mta;
    U cookie;
    refs = 1;
    if (CoInitializeEx(NULL, 2) ||
        CoRegisterClassObject(cls, &factory, 1, 1, &cookie) || refs != 2) return 1;
    B id[16];
    limit = 8;
    if (WriteClassStm(&stream, cls) != 0x8003001d) return 2;
    n = 0;
    if (ReadClassStm(&stream, id) != 0x8003001e) return 3;
    n = 0;
    limit = 17;
    if (OleSaveToStream(&persist, &stream) || saved != 1 || n != 17) return 4;
    for (U i = 0; i < 16; ++i) if (data[i] != cls[i]) return 5;
    n = 0;
    void *result = NULL;
    if (OleLoadFromStream(&stream, iid, &result) || result != &persist ||
        loaded != 1 || n != 17 || release(result) != 2) return 6;
    error = 0x80070005;
    n = 0;
    if (OleLoadFromStream(&stream, iid, &result) != error || result || refs != 2) return 7;
    n = 0;
    for (U i = 0; i < 16; ++i) data[i] = 0;
    if (OleLoadFromStream(&stream, iid, &result) || result || n != 16 || loaded != 2) return 8;
    if (CoRevokeClassObject(cookie) || refs != 1) return 9;
    U result_code = test_running();
    if (!result_code) result_code = test_bind();
#ifdef _WIN64
    if (!result_code) result_code = test_imaging();
#endif
    if (!result_code) result_code = test_monikers();
    if (!result_code) result_code = test_items();
    CoUninitialize();
    return result_code;
}
void mainCRTStartup(void) { ExitProcess(test()); }
