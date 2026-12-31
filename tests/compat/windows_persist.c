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
IMPORT CreateItemMoniker(const uint16_t *, const uint16_t *, Moniker **);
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
    U kind, ha, hb;
    uint16_t *display;
    B classid[16];
    if (CreateItemMoniker(L"!", NULL, &a) != 0x80070057 || a ||
        CreateItemMoniker(L"!", L"Example", &a) ||
        CreateItemMoniker(NULL, L"EXAMPLE", &b) ||
        MK(a,22,U *)(a,&kind) || kind != 4 ||
        MK(a,3,B *)(a,classid) || classid[0] != 4 || classid[1] != 3 ||
        MK(a,14,U *)(a,&ha) || MK(b,14,U *)(b,&hb) || ha != hb ||
        MK(a,20,void *,void *,uint16_t **)(a,NULL,NULL,&display)) return 74;
    for (U i = 0; i < 9; ++i)
        if (display[i] != L"!Example"[i]) return 75;
    CoTaskMemFree(display);
    if (MK(rot,3,U,void *,Moniker *,U *)(rot,1,&persist,a,&cookie) ||
        MK(rot,6,Moniker *,void **)(rot,b,&obj) || obj != &persist) return 76;
    release(obj);
    if (MK(rot,4,U)(rot,cookie) || refs != before ||
        MK(a,2)(a) || MK(b,2)(b)) return 77;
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
IMPORT SHGetPathFromIDListEx(const uint16_t *, uint16_t *, U, U);
IMPORT SHGetMalloc(void ***);
IMPORT SHGetPathFromIDListA(const uint16_t *, char *);
IMPORT SHGetPathFromIDListW(const uint16_t *, uint16_t *);
__declspec(dllimport) uint16_t *API ILCreateFromPathW(const uint16_t *);
__declspec(dllimport) void API ILFree(void *);
IMPORT GetCurrentProcessExplicitAppUserModelID(uint16_t **);
IMPORT SetCurrentProcessExplicitAppUserModelID(const uint16_t *);
typedef struct { U type; uint16_t *text; } ShellString;
typedef struct {
    U (API *query)(void *, const B *, void **);
    U (API *add)(void *);
    U (API *release)(void *);
    U (API *parse)(void *, void *, void *, const uint16_t *, U *, uint16_t **, U *);
    void *enumerate;
    U (API *bind)(void *, uint16_t *, void *, const B *, void **);
    void *storage;
    U (API *compare)(void *, uintptr_t, uint16_t *, uint16_t *);
    void *view;
    U (API *attributes)(void *, U, uint16_t **, U *);
    void *ui;
    U (API *display)(void *, uint16_t *, U, ShellString *);
} Desktop;
IMPORT SHGetDesktopFolder(Desktop ***);
IMPORT SHBindToParent(const uint16_t *, const B *, Desktop ***, uint16_t **);
__declspec(dllimport) uint16_t *API ILCombine(const void *, const void *);
__declspec(dllimport) uint16_t *API ILClone(const void *);
__declspec(dllimport) uint16_t *API ILFindLastID(const void *);
__declspec(dllimport) uint16_t *API ILCloneFirst(const void *);
IMPORT ILRemoveLastID(void *);
__declspec(dllimport) void *API GetModuleHandleA(const char *);
__declspec(dllimport) void *API GetProcAddress(void *, const char *);
static U test_combine(const uint16_t *path, uint16_t *list) {
#ifdef _WIN64
    void *module = GetModuleHandleA("shell32.dll");
    static const char *names[] = {"ILFindLastID", "ILRemoveLastID", "ILClone", "ILCloneFirst",
                                  "ILCombine", "ILGetSize", "ILGetNext", "ILFree", "SHCreateDirectory"};
    static const U ordinals[] = {16, 17, 18, 19, 25, 152, 153, 155, 165};
    if (!module || GetProcAddress(module, (const char *)22)) return 100;
    for (U i = 0; i < sizeof ordinals/sizeof ordinals[0]; ++i) {
        void *fn = GetProcAddress(module, names[i]);
        if (!fn || fn != GetProcAddress(module, (const char *)(uintptr_t)ordinals[i]))
            return 101 + i;
    }
#endif
    const B odd[] = {3,0,9,0,0}, invalid[] = {1,0,0,0};
    uint16_t root = 0, text[260];
    if (ILCombine(NULL, NULL) || ILCombine(invalid, NULL)) return 105;
    B *joined = (B *)ILCombine(odd, odd);
    if (!joined || joined[2] != 9 || joined[3] != 3 || joined[5] != 9 ||
        joined[6] || joined[7]) return 106;
#ifdef _WIN64
    U (*size)(const void *) = GetProcAddress(module, "ILGetSize");
    const B *(*next)(const void *) = GetProcAddress(module, "ILGetNext");
    if (!next || next(NULL) || next(invalid) || next(&root) || next(joined) != joined + 3 ||
        next(joined + 3) != joined + 6 || next(joined + 6)) return 140;
    if (!size || size(NULL) || size(invalid) || size(&root) != 2 || size(odd) != 5 ||
        size(joined) != 8 || size(list) < 4) return 111;
#endif
    if ((B *)ILFindLastID(joined) != joined + 3 || !ILRemoveLastID(joined) ||
        (B *)ILFindLastID(joined) != joined || !ILRemoveLastID(joined) ||
        ILRemoveLastID(joined)) return 110;
    ILFree(joined);
    uint16_t *drive = ILCloneFirst(list);
    if (!drive || !SHGetPathFromIDListW(drive, text) || text[0] != 'C' || text[3]) return 111;
    ILFree(drive);
    uint16_t *base = ILCreateFromPathW(L"C:\\");
    if (!base) return 107;
    uint16_t *items[] = {ILCombine(base, (B *)list + *list), ILCombine(&root, list),
                         ILCombine(NULL, list), ILClone(list)};
    ILFree(base);
    for (U i = 0; i < 4; ++i) {
        if (!items[i] || items[i] == list || !SHGetPathFromIDListW(items[i], text)) return 108;
        for (U j = 0; ; ++j) {
            if (path[j] != text[j]) return 109;
            if (!text[j]) break;
        }
        ILFree(items[i]);
    }
    return 0;
}
typedef struct {
    U (API *query)(void *, const B *, void **);
    U (API *add)(void *);
    U (API *release)(void *);
    U (API *bind)(void *, void *, const B *, const B *, void **);
    U (API *parent)(void *, void **);
    U (API *name)(void *, U, uint16_t **);
    U (API *flags)(void *, U, U *);
    U (API *compare)(void *, void *, U, int *);
} Item;
IMPORT SHCreateItemFromIDList(const uint16_t *, const B *, Item ***);
IMPORT SHCreateItemFromParsingName(const uint16_t *, void *, const B *, Item ***);
static U test_shell_item(const uint16_t *path, const B *folder) {
    static const B id[16] = {0x1e,0x6d,0x82,0x43,0x18,0xe7,0xee,0x42,
                             0xbc,0x55,0xa1,0xe2,0x61,0xc3,0x7b,0xfe};
    static const B handler[16] = {0x24,0xe2,0x81,0x39,0x59,0xf5,0xd3,0x11,
                                  0x8e,0x3a,0x00,0xc0,0x4f,0x68,0x37,0xd5};
    Item **a, **b, **parent;
    // The WXE picker returns native guest paths. Keep this namespace
    // distinct from a backslash-prefixed path relative to the drive.
    static const uint16_t native[] = L"/System/bin/wxe";
    if (SHCreateItemFromParsingName(native, NULL, id, &a)) return 130;
    uint16_t *native_name;
    if ((*a)->name(a, 0x80058000, &native_name) || !native_name) return 131;
    for (U i = 0; i < sizeof native/2; ++i)
        if (native_name[i] != native[i]) return 132;
    CoTaskMemFree(native_name);
    (*a)->release(a);
    if (!SHCreateItemFromParsingName(L"/System/../System", NULL, id, &a) || a) return 133;
    uint16_t *list = ILCreateFromPathW(path);
    if (!list || SHCreateItemFromIDList(list, id, &a)) return 120;
    ILFree(list);
    if (!SHCreateItemFromParsingName(L"C:\\missing-item-1218", NULL, id, &b) || b ||
        SHCreateItemFromParsingName(path, NULL, folder, &b) != 0x80004002 || b ||
        SHCreateItemFromParsingName(path, NULL, id, &b)) return 121;
    int order = 1;
    U flags;
    if ((*a)->compare(a, b, 0, &order) || order ||
        (*a)->flags(a, 0x60000000, &flags) != 1 || flags != 0x40000000) return 122;
    (*b)->release(b);
    uint16_t *name;
    if ((*a)->name(a, 0x80058000, &name) || !name) return 123;
    for (U i = 0; ; ++i) {
        if (path[i] != name[i]) return 124;
        if (!path[i]) break;
    }
    CoTaskMemFree(name);
    if ((*a)->parent(a, (void **)&parent) ||
        (*a)->compare(a, parent, 0, &order) != 1 || order <= 0) return 125;
    (*a)->release(a);
    if ((*parent)->flags(parent, 0x60000000, &flags) || flags != 0x60000000 ||
        (*parent)->name(parent, 0, &name) || !name) return 126;
    for (U i = 0; i < sizeof L"System32"/2; ++i)
        if (name[i] != L"System32"[i]) return 127;
    CoTaskMemFree(name);
    Desktop **dir;
    if ((*parent)->bind(parent, NULL, handler, folder, (void **)&dir)) return 128;
    (*parent)->release(parent);
    if ((*dir)->parse(dir, NULL, NULL, L"kernel32.dll", NULL, &list, NULL)) return 129;
    ILFree(list);
    (*dir)->release(dir);
    return 0;
}
static U test_desktop(const uint16_t *path) {
    static const B folder[16] = {0xe6,0x14,0x02,0,[8] = 0xc0,[15] = 0x46};
    Desktop **d;
    void *other;
    if (!SHGetDesktopFolder(NULL) || SHGetDesktopFolder(&d) || !d ||
        (*d)->query(d, folder, &other) || other != d || (*d)->release(other) != 1 ||
        (*d)->query(d, iid, &other) != 0x80004002 || other) return 92;
    uint16_t *list;
    U attrs = 0x60000000, used;
    if ((*d)->parse(d, NULL, NULL, path, &used, &list, &attrs) || !list ||
        attrs != 0x40000000 || !used || path[used]) return 93;
    Desktop **parent;
    uint16_t *last, *relative;
    if (SHBindToParent(list, folder, &parent, &last) || last != ILFindLastID(list)) return 113;
    ShellString full;
    if ((*parent)->display(parent, last, 0x8000, &full) || full.type || !full.text) return 114;
    for (U i = 0; i <= used; ++i) if (path[i] != full.text[i]) return 115;
    CoTaskMemFree(full.text);
    U count;
    attrs = 0x60000000;
    if ((*parent)->parse(parent, NULL, NULL, L"kernel32.dll", &count, &relative, &attrs) ||
        count != 12 || attrs != 0x40000000 || (*parent)->compare(parent, 0, last, relative))
        return 116;
    ILFree(relative);
    if (!(*parent)->bind(parent, last, NULL, folder, &other) || other ||
        !(*parent)->parse(parent, NULL, NULL, L"..", NULL, &relative, NULL) || relative)
        return 117;
    (*parent)->release(parent);
    uint16_t *dir = ILCreateFromPathW(L"C:\\Windows");
    if (!dir || (*d)->bind(d, dir, NULL, folder, (void **)&parent)) return 118;
    ILFree(dir);
    attrs = 0x60000000;
    if ((*parent)->parse(parent, NULL, NULL, L"System32\\kernel32.dll", NULL, &relative, NULL) ||
        (*parent)->attributes(parent, 1, &relative, &attrs) || attrs != 0x40000000) return 119;
    ILFree(relative);
    (*parent)->release(parent);
    U code = test_shell_item(path, folder);
    if (!code) code = test_combine(path, list);
    if (code) return code;
    attrs = 0x60000000;
    if ((*d)->attributes(d, 1, &list, &attrs) || attrs != 0x40000000 ||
        (*d)->compare(d, 0, list, list)) return 94;
    ShellString name;
    if ((*d)->display(d, list, 0x8000, &name) || name.type || !name.text) return 95;
    for (U i = 0; i <= used; ++i) if (path[i] != name.text[i]) return 96;
    CoTaskMemFree(name.text);
    if ((*d)->display(d, list, 1, &name) || name.type || !name.text) return 97;
    for (U i = 0; i < sizeof L"kernel32.dll"/2; ++i)
        if (L"kernel32.dll"[i] != name.text[i]) return 98;
    CoTaskMemFree(name.text);
    ILFree(list);
    if (!(*d)->parse(d, NULL, NULL, L"invalid", &used, &list, &attrs) ||
        list || used || attrs || (*d)->release(d)) return 99;
    return 0;
}
#ifdef _WIN64
static U read_header(void *self, uint64_t pos, B *out, U n, U *count) {
    const B *bytes = ((const B **)self)[1];
    if (pos || n != 8) return 0x80070057;
    for (U i = 0; i < n; ++i) out[i] = bytes[i];
    *count = n;
    return 0;
}
static U test_storage_probe(const uint16_t *path) {
    void *ole = GetModuleHandleA("ole32.dll");
    U (*is_file)(const uint16_t *) = GetProcAddress(ole, "StgIsStorageFile");
    U (*is_bytes)(void *) = GetProcAddress(ole, "StgIsStorageILockBytes");
    typedef U (*Open)(const void *, void *, U, void *, U, void **);
    Open open_file = GetProcAddress(ole, "StgOpenStorage");
    Open open_bytes = GetProcAddress(ole, "StgOpenStorageOnILockBytes");
    static const B magic[] = {0xd0,0xcf,0x11,0xe0,0xa1,0xb1,0x1a,0xe1};
    const void *methods[] = {NULL,NULL,NULL,read_header};
    const void *lock[] = {methods,"ordinary"};
    void *store = (void *)1;
    if (!is_file || !is_bytes || !open_file || !open_bytes || is_file(path) != 1 ||
        open_file(path, NULL, 0x40, NULL, 0, &store) != 0x80030050 || store ||
        !(is_file(L"C:\\Windows\\wxe-no-storage.tmp") & 0x80000000u) ||
        is_bytes(lock) != 1 || open_bytes(lock, NULL, 0x40, NULL, 0, &store) != 0x800300fb ||
        store) return 133;
    lock[1] = "PK\x03\x04\x00\x00\x00\x00";
    if (is_bytes(lock) != 1) return 134;
    lock[1] = magic;
    if (is_bytes(lock)) return 135; // windows_storage64.c opens real ones
    return 0;
}
#endif
static U test_items(void) {
    static const uint16_t path[] = L"C:\\Windows\\System32\\kernel32.dll";
#ifdef _WIN64
    U probe = test_storage_probe(path);
    if (probe) return probe;
#endif
    U (API *props)(const uint16_t *, void *, U, const U *, void *) =
        GetProcAddress(GetModuleHandleA("shell32.dll"), "SHGetPropertyStoreFromParsingName");
    static const U pid[] = {0x886d8eeb,0x44468cf2,0xbacd028d,0x99cfbd1d};
    void **store = NULL;
    if (!props || props(L"C:\\Windows\\wxe-no-property-file.tmp", NULL, 0, pid, &store) != 0x80070002 ||
        store || props(path, NULL, 0, pid, &store) || !store) return 130;
    void **methods = *store;
    U key[5], total;
    // PROPVARIANT occupies 16 bytes on PE32, 24 on PE32+. Keep a guard
    // immediately after it for both GetValue and PropVariantClear.
    enum { words = 1 + sizeof(void *) / 4 };
    const uint64_t guard = UINT64_C(0xaabbccdd11223344);
    uint64_t value[words + 1];
    value[words] = guard;
    U (API *get)(void *, U *, void *) = methods[5];
    if (((U (API *)(void *, U *))methods[3])(store, &total) || total < 5 ||
        ((U (API *)(void *, U, U *))methods[4])(store, 0, key) || key[4] != 12 ||
        get(store, key, value) || value[words] != guard ||
        value[0] != 21 || !value[1]) return 131;
    U (API *clear)(uint64_t *) = GetProcAddress(GetModuleHandleA("ole32.dll"), "PropVariantClear");
    if (!clear || clear(value) || value[words] != guard) return 134;
    for (U i = 0; i < words; ++i) if (value[i]) return 134;
    if (clear(value) || value[words] != guard) return 134;
    U previous = refs;
    add(&persist);
    value[0] = 13;
    value[1] = (uintptr_t)&persist;
    if (clear(value) || value[0] || refs != previous || value[words] != guard) return 135;
    value[0] = 0xffff;
    if (clear(value) != 0x80030057 || value[0] != 0xffff || value[words] != guard) return 136;
    key[4] = 99999;
    for (U i = 0; i < words; ++i) value[i] = UINT64_MAX;
    if (get(store, key, value) || value[words] != guard) return 132;
    for (U i = 0; i < words; ++i) if (value[i]) return 132;
    if (((U (API *)(void *))methods[2])(store)) return 132;
    Moniker *ctx;
    if (CreateBindCtx(0, &ctx) || props(path, ctx, 8, pid, &store) || !store ||
        MK(ctx,2)(ctx) || MK((Moniker *)store,2)((Moniker *)store)) return 133;
    uint16_t *list, *copy, text[260];
#ifdef _WIN64
    U (*known_list)(const U *, U, uintptr_t, uint16_t **) =
        GetProcAddress(GetModuleHandleA("shell32.dll"), "SHGetKnownFolderIDList");
    void (*settings)(U *, U) = GetProcAddress(GetModuleHandleA("shell32.dll"), "SHGetSettings");
    U display = 0x80000010;
    if (!settings) return 141;
    settings(&display, 0x22);
    if (display != 0x8000001a) return 142;
    settings(&display, 0x888);
    if (display != 0x8000012a) return 143;
    static const U windows[] = {0xf38bf404, 0x42f21d43, 0xde670593, 0x23fc280b};
    if (!known_list || known_list(windows, 0, 1, &list) != 0x80070057 || list ||
        known_list(windows, 0, 0, &list) || !list || !SHGetPathFromIDListW(list, text))
        return 137;
    struct { uintptr_t icon; U index, attrs; uint16_t name[260], type[80]; } info;
    uintptr_t (*file_info)(const uint16_t *, U, void *, U, U) =
        GetProcAddress(GetModuleHandleA("shell32.dll"), "SHGetFileInfoW");
    if (!file_info || file_info(list, 0, &info, sizeof info - 1, 0xe08) ||
        !file_info(list, 0, &info, sizeof info, 0xe08) ||
        (info.attrs & 0x60000000) != 0x60000000 || info.name[0] != 'W' ||
        info.name[7] || !info.type[0] || !file_info(path, 0, &info, sizeof info, 0x200) ||
        info.name[0] != 'k' || info.name[12]) return 139;
    for (U i = 0; i < sizeof L"C:\\Windows" / 2; ++i)
        if (text[i] != L"C:\\Windows"[i]) return 138;
    ILFree(list);
#endif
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
    char ansi[261];
    ansi[260] = '!';
    if (!SHGetPathFromIDListA(list, ansi) || ansi[260] != '!' ||
        SHGetPathFromIDListA(list, NULL)) return 113;
    for (U i = 0; i < sizeof "C:\\Windows"; ++i)
        if (ansi[i] != "C:\\Windows"[i]) return 114;
    void **allocator = NULL;
    if (!SHGetMalloc(NULL) || SHGetMalloc(&allocator) || !allocator) return 115;
    void **allocator_methods = *allocator;
    ((void (API *)(void *, void *))allocator_methods[5])(allocator, list);
    ((U (API *)(void *))allocator_methods[2])(allocator);
    U attrs;
    if (SHParseDisplayName(path, NULL, &list, 0x60000000, &attrs) || !list ||
        attrs != 0x40000000 || !SHGetPathFromIDListW(list, text)) return 18;
    for (U i = 0; i < sizeof(path)/sizeof(*path); ++i)
        if (path[i] != text[i]) return 19;
    U cap = sizeof(path) / sizeof(*path);
    text[cap-1] = '!';
    if (SHGetPathFromIDListEx(list, text, 0, 0) || *text != 'C' ||
        SHGetPathFromIDListEx(list, text, cap-1, 0) || *text || text[cap-1] != '!' ||
        !SHGetPathFromIDListEx(list, text, cap, 0) || text[cap-1]) return 112;
    list[0] = 3;
    if (SHGetPathFromIDListW(list, text) || *text) return 20;
    if (SHGetPathFromIDListA(list, ansi) || *ansi || ansi[260] != '!') return 115;
    CoTaskMemFree(list);
    list = ILCreateFromPathW(path);
    if (!list || !SHGetPathFromIDListW(list, text)) return 21;
    ILFree(list);
    if (SHParseDisplayName(L"C:\\Windows", NULL, &list, 0x20000000, &attrs) ||
        !list || attrs != 0x20000000) return 22;
    ILFree(list);
    if (!SHParseDisplayName(L"C:\\Windows\\..\\missing", NULL, &list, 0, &attrs) ||
        list || attrs) return 23;
    return test_desktop(path);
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

#ifdef _WIN64
static U test_filter(void) {
    U (API *set_filter)(void *, void **) =
        GetProcAddress(GetModuleHandleA("ole32.dll"), "CoRegisterMessageFilter");
    if (!set_filter) return 111;
    refs = 1;
    void *old = &persist;
    if (CoInitializeEx(NULL, 0) || set_filter(&persist, &old) != 1 || old || refs != 1)
        return 112;
    CoUninitialize();
    if (CoInitializeEx(NULL, 2) || set_filter(&persist, &old) || old || refs != 2)
        return 113;
    if (set_filter(&factory, &old) || old != &persist || refs != 3 || release(old) != 2)
        return 114;
    if (set_filter(NULL, NULL) || refs != 1 || set_filter(&persist, NULL)) return 115;
    if (CoInitializeEx(NULL, 2) != 1) return 116;
    CoUninitialize();
    if (refs != 2) return 117;
    CoUninitialize();
    return refs == 1 ? 0 : 118;
}
#endif

static U test(void) {
#ifdef _WIN64
    U filter = test_filter();
    if (filter) return filter;
#endif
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
