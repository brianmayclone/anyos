// SPDX-License-Identifier: MIT
// Calls between the apartments of one process: IContextCallback in both
// widths, proxies from a stream in PE32+.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef struct { uint8_t b[16]; } Guid;
typedef struct { uintptr_t h; U msg; uintptr_t w, l; U time; int x, y; U extra; } Msg;
API(U) CoInitializeEx(void *, U);
API(void) CoUninitialize(void);
API(U) CoGetObjectContext(const Guid *, void **);
API(U) CoGetMarshalSizeMax(U *, const Guid *, void *, U, void *, U);
API(U) CoMarshalInterThreadInterfaceInStream(const Guid *, void *, void **);
API(U) CoGetInterfaceAndReleaseStream(void *, const Guid *, void **);
API(U) CoReleaseMarshalData(void *);
API(int) PeekMessageW(Msg *, uintptr_t, U, U, U);
API(U) GetCurrentThreadId(void);
API(void) Sleep(U);
API(uintptr_t) CreateThread(void *, uintptr_t, U(__stdcall *)(void *), void *, U, U *);
API(U) WaitForSingleObject(uintptr_t, U);
API(int) GetExitCodeThread(uintptr_t, U *);
API(void) ExitProcess(unsigned);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}}, callback = {{0xda, 1, [8] = 0xc0, [15] = 0x46}},
                  dispatch = {{0, 4, 2, [8] = 0xc0, [15] = 0x46}};
#define VT(o) (*(void ***)(o))
#define QUERY(o, iid, out) ((U(__stdcall *)(void *, const Guid *, void **))VT(o)[0])(o, iid, out)
#define RELEASE(o) ((U(__stdcall *)(void *))VT(o)[2])(o)
#define INVOKE(o, f, d) ((U(__stdcall *)(void *, U(__stdcall *)(void *), void *, const Guid *, int, void *))VT(o)[3])(o, f, d, &callback, 2, 0)

static U home, refs, last_release, called;
static int same(const Guid *a, const Guid *b) {
    for (int i = 0; i < 16; ++i) if (a->b[i] != b->b[i]) return 0;
    return 1;
}
typedef struct { const void *const *vt; } Object;
static U __stdcall add(Object *o) { (void)o; return __atomic_add_fetch(&refs, 1, __ATOMIC_SEQ_CST); }
static U __stdcall release(Object *o) { (void)o; last_release = GetCurrentThreadId(); return __atomic_sub_fetch(&refs, 1, __ATOMIC_SEQ_CST); }
static U __stdcall query(Object *o, const Guid *iid, void **out) {
    *out = 0;
    if (!same(iid, &unknown) && !same(iid, &dispatch)) return 0x80004002;
    add(o);
    *out = o;
    return 0;
}
static U __stdcall count(Object *o, U *n) { (void)o; called = GetCurrentThreadId(); *n = 0; return 0; }
static U __stdcall nothing(void) { return 0x80004001; }
static const void *const methods[] = {query, add, release, count, nothing, nothing, nothing};
__attribute__((unused)) static Object object = {methods};

static void *home_context, *shared_context;
__attribute__((unused)) static void *stream, *stream2, *stream3;
static U ran;
static U __stdcall note(void *data) { *(U *)data = GetCurrentThreadId(); return 0x8000000b; }
static U __stdcall nested(void *data) { // from the STA into the MTA while that one waits
    U other = 0;
    if (INVOKE(shared_context, note, &other) != 0x8000000b) return 1;
    *(U *)data = other;
    return 0;
}
static U __stdcall worker(void *unused) {
    (void)unused;
    U other = 0;
    if (CoInitializeEx(0, 0) || CoGetObjectContext(&callback, &shared_context)) return __LINE__;
    if (INVOKE(home_context, note, &ran) != 0x8000000b || ran != home) return __LINE__;
    if (INVOKE(shared_context, note, &ran) != 0x8000000b || ran != GetCurrentThreadId()) return __LINE__;
    if (INVOKE(home_context, nested, &other) || !other || other == home) return __LINE__;
#ifdef _M_X64
    void *proxy, *face;
    U n = 9;
    if (CoGetInterfaceAndReleaseStream(stream, &unknown, &proxy) || proxy == &object) return __LINE__;
    if (QUERY(proxy, &dispatch, &face)) return __LINE__;
    if (((U(__stdcall *)(void *, U *))VT(face)[3])(face, &n) || n || called != home) return __LINE__;
    if (QUERY(proxy, &callback, &shared_context) != 0x80004002) return __LINE__;
    RELEASE(face);
    RELEASE(proxy);
    if (CoReleaseMarshalData(stream2)) return __LINE__;
    if (!CoReleaseMarshalData(stream3)) return __LINE__; // the stream is at its end
#endif
    CoUninitialize();
    return 0;
}

void mainCRTStartup(void) {
    Msg m;
    U code = 0, size = 0;
    home = GetCurrentThreadId();
    refs = 1;
    CHECK(!CoInitializeEx(0, 2) && !CoGetObjectContext(&callback, &home_context));
#ifdef _M_X64
    CHECK(!CoGetMarshalSizeMax(&size, &unknown, &object, 3, 0, 0) && size >= 16);
    CHECK(!CoMarshalInterThreadInterfaceInStream(&unknown, &object, &stream));
    CHECK(!CoMarshalInterThreadInterfaceInStream(&dispatch, &object, &stream2) && refs == 3);
    CHECK(!CoMarshalInterThreadInterfaceInStream(&unknown, &object, &stream3));
    CHECK(!CoReleaseMarshalData(stream3) && refs == 3);
#endif
    (void)size;
    uintptr_t thread = CreateThread(0, 0, worker, 0, 0, 0);
    CHECK(thread);
    for (int i = 0; WaitForSingleObject(thread, 0) == 258; ++i) {
        CHECK(i < 20000);
        PeekMessageW(&m, 0, 0, 0, 1);
        Sleep(1);
    }
    CHECK(GetExitCodeThread(thread, &code));
    if (code) ExitProcess(1000 + code);
#ifdef _M_X64
    // Everything was released, by the thread that owns the object.
    for (int i = 0; refs != 1 && i < 3000; ++i) PeekMessageW(&m, 0, 0, 0, 1), Sleep(1);
    CHECK(refs == 1 && last_release == home);
#endif
    CoUninitialize();
    CHECK(!CoInitializeEx(0, 2) && INVOKE(home_context, note, &ran) == 0x80010108);
    ExitProcess(0);
}
