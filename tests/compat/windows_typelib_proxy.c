// SPDX-License-Identifier: MIT
// An object whose interface is only described by a type library is called from
// another apartment. IFont of the standard library has texts, numbers and
// objects in both directions, and one method that cannot travel. PE32+.
#include <stdint.h>
#define API(type) __declspec(dllimport) type
typedef uint32_t U;
typedef uint16_t W;
typedef struct { U a; W b, c; uint8_t d[8]; } Guid;
typedef struct { uintptr_t h; U msg; uintptr_t w, l; U time; int x, y; U extra; } Msg;
API(U) CoInitializeEx(void *, U);
API(void) CoUninitialize(void);
API(U) CoMarshalInterThreadInterfaceInStream(const Guid *, void *, void **);
API(U) CoGetInterfaceAndReleaseStream(void *, const Guid *, void **);
API(W *) SysAllocString(const W *);
API(void) SysFreeString(W *);
API(U) SysStringLen(const W *);
API(int) PeekMessageW(Msg *, uintptr_t, U, U, U);
API(U) GetCurrentThreadId(void);
API(void) Sleep(U);
API(uintptr_t) CreateThread(void *, uintptr_t, U (*)(void *), void *, U, U *);
API(U) WaitForSingleObject(uintptr_t, U);
API(int) GetExitCodeThread(uintptr_t, U *);
API(void) ExitProcess(unsigned);
API(int) RegCreateKeyExW(uintptr_t, const W *, U, W *, U, U, void *, uintptr_t *, U *);
API(int) RegSetValueExW(uintptr_t, const W *, U, U, const void *, U);
API(int) RegCloseKey(uintptr_t);
API(int) RegDeleteTreeW(uintptr_t, const W *);
static const uintptr_t users = (uintptr_t)(intptr_t)(int)0x80000001;
static const W key_text[] = L"Software\\Classes\\Interface\\{BEF6E002-A874-101A-8BBA-00AA00300CAB}";
static const Guid unknown = {0, 0, 0, {0xc0, [7] = 0x46}},
                  font = {0xbef6e002, 0xa874, 0x101a, {0x8b, 0xba, 0, 0xaa, 0, 0x30, 0x0c, 0xab}};
static int same(const Guid *x, const Guid *y) {
    const uint64_t *a = (const uint64_t *)x, *b = (const uint64_t *)y;
    return a[0] == b[0] && a[1] == b[1];
}

typedef struct Font Font;
struct Font { const void *const *vt; U refs; W *name; int64_t size; short bold, weight; Font *equal; };
static U home, elsewhere, met;
static Font fonts[2];
static void enter(void) { if (GetCurrentThreadId() != home) ++elsewhere; }
static U query(Font *f, const Guid *iid, void **out) {
    *out = same(iid, &unknown) || same(iid, &font) ? f : 0;
    if (*out) ++f->refs;
    return *out ? 0 : 0x80004002;
}
static U add(Font *f) { return __atomic_add_fetch(&f->refs, 1, __ATOMIC_SEQ_CST); }
static U release(Font *f) { return __atomic_sub_fetch(&f->refs, 1, __ATOMIC_SEQ_CST); }
static U get_name(Font *f, W **out) { enter(); *out = f->name ? SysAllocString(f->name) : 0; return 0; }
static U put_name(Font *f, W *name) { enter(); SysFreeString(f->name); f->name = name ? SysAllocString(name) : 0; return 0; }
static U get_size(Font *f, int64_t *out) { enter(); *out = f->size; return 0; }
static U put_size(Font *f, int64_t size) { enter(); f->size = size; return 0; }
static U get_bold(Font *f, int *out) { enter(); *(short *)out = f->bold; return 0; }
static U put_bold(Font *f, int bold) { enter(); f->bold = (short)bold; return 0; }
static U get_weight(Font *f, short *out) { enter(); *out = f->weight; return 0; }
static U put_weight(Font *f, short weight) { enter(); f->weight = weight; return weight < 0 ? 0x80070057 : 0; }
static U get_handle(Font *f, U *out) { (void)f; enter(); *out = 0x12345678; return 0; }
static U clone(Font *f, Font **out) { enter(); (void)f; *out = &fonts[1]; add(*out); return 0; }
static U is_equal(Font *f, Font *other) { enter(); f->equal = other; return other == f ? 0 : 1; }
static U set_ratio(Font *f, int a, int b) { (void)f; enter(); return a == -7 && b == 1 << 30 ? 0 : 0x80004005; }
static U metrics(Font *f, void *p) { (void)f, (void)p; ++met; return 0; }
static U nothing(void) { return 0x80004001; }
static const void *const methods[] = {query, add, release, get_name, put_name, get_size, put_size, get_bold, put_bold,
    nothing, nothing, nothing, nothing, nothing, nothing, get_weight, put_weight, nothing, nothing, get_handle, clone,
    is_equal, set_ratio, metrics, nothing, nothing, nothing};
static Font fonts[2] = {{methods, 1, 0, 0, 0, 0, 0}, {methods, 1, 0, 77, 0, 0, 0}};
#define CALL(o, n, ...) (((U (*)())(*(void *const *const *)(o))[n])(o, __VA_ARGS__))
#define CHECK(x) if (!(x)) return __LINE__

static U client(void *stream) {
    Font *f = 0, *other = 0;
    CHECK(!CoInitializeEx(0, 0));
    CHECK(!CoGetInterfaceAndReleaseStream(stream, &font, (void **)&f) && f && f != fonts);
    W *text = (W *)1;
    CHECK(!CALL(f, 3, &text) && !text);
    text = SysAllocString(L"J\x00e4ger & S\x00f6hne");
    CHECK(!CALL(f, 4, text));
    SysFreeString(text);
    CHECK(!CALL(f, 3, &text) && SysStringLen(text) == 13 && text[1] == 0xe4 && text[12] == 'e');
    SysFreeString(text);
    int64_t size = 0;
    CHECK(!CALL(f, 6, (int64_t)-123456789012345) && !CALL(f, 5, &size) && size == -123456789012345);
    int guard[2] = {0x55555555, 0x55555555};
    CHECK(!CALL(f, 8, 0xffff) && !CALL(f, 7, guard) && (guard[0] & 0xffff) == 0xffff && guard[0] >> 16 == 0x5555);
    short weight[2] = {0, 0x5555};
    CHECK(!CALL(f, 16, 700) && !CALL(f, 15, weight) && weight[0] == 700 && weight[1] == 0x5555);
    CHECK(CALL(f, 16, -1) == 0x80070057); // the answer of the method, not of the call
    U handle = 0;
    CHECK(!CALL(f, 19, &handle) && handle == 0x12345678);
    CHECK(!CALL(f, 20, &other) && other && other != f && other != &fonts[1]);
    size = 0;
    CHECK(!CALL(other, 5, &size) && size == 77);
    CHECK(CALL(f, 21, other) == 1 && fonts[0].equal == &fonts[1]); // it comes home as itself
    CHECK(!CALL(f, 21, f) && fonts[0].equal == &fonts[0]);
    CHECK(CALL(f, 21, (Font *)0) == 1 && !fonts[0].equal);
    CHECK(!CALL(f, 22, -7, 1 << 30));
    CHECK(CALL(f, 23, guard) >> 31 && !met); // nobody knows what is behind a void pointer
    CHECK(!CALL(f, 19, &handle));
    void *back = 0;
    CHECK(!CALL(other, 0, &unknown, &back) && back);
    CALL(back, 2);
    CALL(other, 2);
    CALL(f, 2);
    CoUninitialize();
    return 0;
}
static int enroll(const W *part, const W *name, const W *text) {
    uintptr_t key, inner;
    U n = 0;
    while (text[n]) ++n;
    if (RegCreateKeyExW(users, key_text, 0, 0, 0, 0x2001f, 0, &key, 0)) return 0;
    int bad = RegCreateKeyExW(key, part, 0, 0, 0, 0x2001f, 0, &inner, 0);
    if (!bad) bad = RegSetValueExW(inner, name, 0, 1, text, (n + 1) * 2);
    RegCloseKey(inner);
    RegCloseKey(key);
    return !bad;
}
static U all(void) {
    void *stream = 0;
    home = GetCurrentThreadId();
    CHECK(!CoInitializeEx(0, 2));
    CHECK(enroll(L"ProxyStubClsid32", 0, L"{00020424-0000-0000-C000-000000000046}"));
    CHECK(enroll(L"TypeLib", 0, L"{00020430-0000-0000-C000-000000000046}") && enroll(L"TypeLib", L"Version", L"2.0"));
    CHECK(!CoMarshalInterThreadInterfaceInStream(&font, fonts, &stream) && stream);
    uintptr_t thread = CreateThread(0, 0, client, stream, 0, 0);
    Msg m;
    for (int i = 0; i < 2000 && WaitForSingleObject(thread, 0) == 258; ++i) {
        PeekMessageW(&m, 0, 0, 0, 1);
        Sleep(5);
    }
    U code = 0;
    CHECK(GetExitCodeThread(thread, &code));
    if (code) return code;
    CHECK(!elsewhere);
    for (int i = 0; i < 200 && (fonts[0].refs != 1 || fonts[1].refs != 1); ++i) {
        PeekMessageW(&m, 0, 0, 0, 1);
        Sleep(5);
    }
    CHECK(fonts[0].refs == 1 && fonts[1].refs == 1);
    CoUninitialize();
    return 0;
}
void mainCRTStartup(void) {
    U code = all();
    RegDeleteTreeW(users, key_text);
    ExitProcess(code);
}
