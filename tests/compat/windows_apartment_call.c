// SPDX-License-Identifier: MIT
// Calls between the apartments of one process: IContextCallback and
// IComThreadingInfo in both widths, proxies from a stream in PE32+.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef struct { uint8_t b[16]; } Guid;
typedef struct { uintptr_t h; U msg; uintptr_t w, l; U time; int x, y; U extra; } Msg;
API(U) CoInitializeEx(void *, U);
API(void) CoUninitialize(void);
API(U) CoGetObjectContext(const Guid *, void **);
API(U) CoGetContextToken(void **);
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
                  dispatch = {{0, 4, 2, [8] = 0xc0, [15] = 0x46}},
                  provider = {{0xc1, 0x40, 0x51, 0x6d, 0x36, 0x74, 0xce, 0x11, 0x80, 0x34, 0, 0xaa, 0, 0x60, 9, 0xfa}},
                  strange = {{1, 2, 3, 4, 5, 6, 7, 8, 9}};
#define VT(o) (*(void ***)(o))
#define QUERY(o, iid, out) ((U(__stdcall *)(void *, const Guid *, void **))VT(o)[0])(o, iid, out)
#define RELEASE(o) ((U(__stdcall *)(void *))VT(o)[2])(o)
#define INVOKE(o, f, d) ((U(__stdcall *)(void *, U(__stdcall *)(void *), void *, const Guid *, int, void *))VT(o)[3])(o, f, d, &callback, 2, 0)

// What the context tells about the calling thread, asked through its token
static int thread_is(int apartment, int messages) {
    static const Guid threading = {{0xce, 1, [8] = 0xc0, [15] = 0x46}};
    void *token = 0, *info = 0, *back = 0;
    int type = -1, kind = -1;
    Guid id = {{0}}, again = {{1}};
    if (CoGetContextToken(&token) || QUERY(token, &threading, &info) || !info) return 0;
    void **vt = VT(info);
    if (((U(__stdcall *)(void *, int *))vt[3])(info, &type) || ((U(__stdcall *)(void *, int *))vt[4])(info, &kind)) return 0;
    if (((U(__stdcall *)(void *, Guid *))vt[5])(info, &id) || ((U(__stdcall *)(void *, Guid *))vt[5])(info, &again)) return 0;
    if (!((U(__stdcall *)(void *, int *))vt[3])(info, 0)) return 0;
    for (int i = 0; i < 16; ++i) if (id.b[i] != again.b[i]) return 0;
    if (QUERY(info, &callback, &back) || back != token) return 0;
    RELEASE(back);
    RELEASE(info);
    return type == apartment && kind == messages;
}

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
// An object that any thread may call, as those of the .NET runtime: it needs
// no proxy inside the process, not even for an interface without one.
static const Guid agile_id = {{0x94, 0x2b, 0xea, 0x94, 0xcc, 0xe9, 0xe0, 0x49, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}};
static U __stdcall free_query(Object *o, const Guid *iid, void **out) {
    *out = 0;
    if (!same(iid, &unknown) && !same(iid, &agile_id) && !same(iid, &strange)) return 0x80004002;
    add(o);
    *out = o;
    return 0;
}
static const void *const free_methods[] = {free_query, add, release};
__attribute__((unused)) static Object free_object = {free_methods};
// An object with a marshaler of its own, whose data only its own class reads.
// It answers for that class as well.
API(U) CoRegisterClassObject(const Guid *, void *, U, U, U *);
API(U) CoRevokeClassObject(U);
static const Guid marshal_id = {{3, [8] = 0xc0, [15] = 0x46}}, factory_id = {{1, [8] = 0xc0, [15] = 0x46}},
                  reader = {{9, 8, 7, 6, 5, 4, 3, 2, 1}};
typedef U(__stdcall *Transfer)(void *, void *, U, U *);
static U written, taken;
static Object own_object, own_marshal, own_factory;
static U __stdcall own_query(Object *o, const Guid *iid, void **out) {
    *out = same(iid, &marshal_id) ? &own_marshal : same(iid, &factory_id) ? &own_factory
         : same(iid, &unknown) || same(iid, &strange) ? &own_object : 0;
    if (*out) add(o);
    return *out ? 0 : 0x80004002;
}
static U __stdcall own_class(Object *o, const Guid *iid, void *p, U context, void *r, U flags, Guid *out) {
    (void)o, (void)iid, (void)p, (void)r;
    *out = reader;
    return context == 3 && !flags ? 0 : 0x80004001;
}
static U __stdcall own_write(Object *o, void *data, const Guid *iid, void *p, U context, void *r, U flags) {
    (void)o, (void)iid, (void)r;
    if (context != 3 || flags) return 0x80004001;
    add(p);
    written = GetCurrentThreadId();
    return ((Transfer)VT(data)[4])(data, &p, sizeof p, 0);
}
static U __stdcall own_read(Object *o, void *data, const Guid *iid, void **out) {
    void *p = 0;
    U n = 0;
    (void)o, (void)iid;
    *out = 0;
    if (((Transfer)VT(data)[3])(data, &p, sizeof p, &n) || n != sizeof p) return 0x8003001e;
    taken = GetCurrentThreadId();
    *out = p;
    return 0;
}
static U __stdcall own_create(Object *o, void *outer, const Guid *iid, void **out) { (void)outer; return own_query(o, iid, out); }
static const void *const own_methods[] = {own_query, add, release},
                  *const own_marshals[] = {own_query, add, release, own_class, nothing, own_write, own_read, nothing, nothing},
                  *const own_factories[] = {own_query, add, release, own_create, nothing};
static Object own_object = {own_methods}, own_marshal = {own_marshals}, own_factory = {own_factories};
// A service provider in the same apartment. It knows one service, and hands
// it out under an interface that nobody can marshal as well.
static U __stdcall provider_query(Object *o, const Guid *iid, void **out) {
    *out = 0;
    if (!same(iid, &unknown) && !same(iid, &provider)) return 0x80004002;
    add(o);
    *out = o;
    return 0;
}
static U __stdcall service(Object *o, const Guid *id, const Guid *iid, void **out) {
    (void)o;
    called = GetCurrentThreadId();
    *out = 0;
    if (same(id, &agile_id)) return free_query(&free_object, iid, out);
    if (same(id, &marshal_id)) return own_query(&own_object, iid, out);
    if (!same(id, &callback)) return 0x80040111;
    if (same(iid, &strange)) {
        add(&object);
        *out = &object;
        return 0;
    }
    return query(&object, iid, out);
}
static const void *const provider_methods[] = {provider_query, add, release, service};
__attribute__((unused)) static Object services = {provider_methods};
#define SERVICE(o, id, iid, out) ((U(__stdcall *)(void *, const Guid *, const Guid *, void **))VT(o)[3])(o, id, iid, out)

static void *home_context, *shared_context;
__attribute__((unused)) static void *stream, *stream2, *stream3, *stream4;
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
    if (!thread_is(1, 0)) return __LINE__;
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
    called = 0;
    if (CoGetInterfaceAndReleaseStream(stream4, &provider, &proxy) || proxy == &services) return __LINE__;
    if (SERVICE(proxy, &callback, &dispatch, &face) || !face || face == &object || called != home) return __LINE__;
    n = 9;
    if (((U(__stdcall *)(void *, U *))VT(face)[3])(face, &n) || n) return __LINE__;
    RELEASE(face);
    if (SERVICE(proxy, &unknown, &dispatch, &face) != 0x80040111 || face) return __LINE__; // the server's answer
    if (!(SERVICE(proxy, &callback, &strange, &face) >> 31) || face) return __LINE__;
    if (SERVICE(proxy, &agile_id, &strange, &face) || face != &free_object) return __LINE__;
    RELEASE(face);
    U cookie = 0;
    if (!(SERVICE(proxy, &marshal_id, &strange, &face) >> 31) || face) return __LINE__; // nobody reads it yet
    RELEASE(&own_object);                                                              // of the lost data
    if (CoRegisterClassObject(&reader, &own_factory, 1, 1, &cookie)) return __LINE__;
    if (SERVICE(proxy, &marshal_id, &strange, &face) || face != &own_object) return __LINE__;
    if (written != home || taken != GetCurrentThreadId() || CoRevokeClassObject(cookie)) return __LINE__;
    RELEASE(face);
    if (SERVICE(proxy, &callback, &unknown, &face) || !face) return __LINE__;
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
    CHECK(thread_is(3, 1)); // APTTYPE_MAINSTA, THDTYPE_PROCESSMESSAGES
#ifdef _M_X64
    CHECK(!CoGetMarshalSizeMax(&size, &unknown, &object, 3, 0, 0) && size >= 16);
    CHECK(!CoMarshalInterThreadInterfaceInStream(&unknown, &object, &stream));
    CHECK(!CoMarshalInterThreadInterfaceInStream(&dispatch, &object, &stream2) && refs == 3);
    CHECK(!CoMarshalInterThreadInterfaceInStream(&unknown, &object, &stream3));
    CHECK(!CoReleaseMarshalData(stream3) && refs == 3);
    CHECK(!CoMarshalInterThreadInterfaceInStream(&provider, &services, &stream4) && refs == 4);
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
