// SPDX-License-Identifier: MIT
// PE32, two independent STAs. The owner pumps messages while the receiver
// invokes a synthetic dual interface described by the EXE's TYPELIB resource.
#include <stdint.h>
#include <stddef.h>

typedef uint32_t U;
typedef struct Object Object;
struct Object {
    const struct VTable {
        U (__stdcall *query)(Object *, const uint8_t *, Object **);
        U (__stdcall *add)(Object *);
        U (__stdcall *release)(Object *);
        void *dispatch[4];
        U (__stdcall *read)(Object *, U, U *);
    } *v;
};

#define API __declspec(dllimport) __stdcall
API U CoInitializeEx(void *, U);
API void CoUninitialize(void);
API U CoMarshalInterThreadInterfaceInStream(const uint8_t *, Object *, void **);
API U CoGetInterfaceAndReleaseStream(void *, const uint8_t *, Object **);
API U GetCurrentThreadId(void);
API U GetTickCount(void);
API U PeekMessageW(void *, U, U, U, U);
API U TranslateMessage(void *);
API U DispatchMessageW(void *);
API void *CreateThread(void *, U, U (__stdcall *)(void *), void *, U, U *);
API U WaitForSingleObject(void *, U);
API int GetExitCodeThread(void *, U *);
API int CloseHandle(void *);
API __declspec(noreturn) void ExitProcess(U);

static const uint8_t iid[16] = {0x51, 0x57, 0x58, 0x45, [8]=0xc0, [15]=0x46};
static const uint8_t other[16] = {0x52, 0x57, 0x58, 0x45, [8]=0xc0, [15]=0x46};
static const uint8_t unknown[16] = {[8]=0xc0, [15]=0x46};
static U owner, calls, refs = 1;

static U __stdcall add(Object *o) {
    (void)o;
    return __atomic_add_fetch(&refs, 1, __ATOMIC_RELAXED);
}
static U __stdcall release(Object *o) {
    (void)o;
    return __atomic_sub_fetch(&refs, 1, __ATOMIC_RELAXED);
}
static Object instance, second;
static U __stdcall query(Object *o, const uint8_t *id, Object **out) {
    (void)o;
    *out = NULL;
    if (GetCurrentThreadId() != owner) return 0x8001010e;
    const uint8_t *wanted = id[0] == iid[0] ? iid : id[0] == other[0] ? other : unknown;
    for (U i = 0; i < 16; ++i)
        if (id[i] != wanted[i]) return 0x80004002;
    *out = wanted == other ? &second : &instance;
    add(*out);
    return 0;
}
static U __stdcall read_on_owner(Object *o, U value, U *out);
static const struct VTable methods = {query, add, release, {NULL}, read_on_owner};
static Object instance = { &methods }, second = { &methods };

static U __stdcall read_on_owner(Object *o, U value, U *out) {
    if (o != (calls == 2 ? &second : &instance) || !out) return 0x80004003;
    if (GetCurrentThreadId() != owner) return 0x8001010e;
    if (value != 0x81234567u + calls) return 0x80070057;
    ++calls;
    *out = GetCurrentThreadId();
    return 0;
}

static U check_second(Object *proxy) {
    Object *view = NULL, *first_id = NULL, *second_id = NULL;
    if (proxy->v->query(proxy, other, &view) || !view) return 40;
    if (view == &second || view == &instance) return 41;
    U status = 0, observed = 0;
    if (proxy->v->query(proxy, unknown, &first_id) || !first_id) status = 42;
    else if (view->v->query(view, unknown, &second_id) || !second_id) status = 43;
    else if (first_id != second_id || first_id == &instance) status = 44;
    else if (view->v->read(view, 0x81234569u, &observed)) status = 45;
    else if (observed != owner) status = 46;
    if (second_id) second_id->v->release(second_id);
    if (first_id) first_id->v->release(first_id);
    view->v->release(view);
    return status;
}

static U __stdcall receive(void *stream) {
    if (GetCurrentThreadId() == owner) return 30;
    if (CoInitializeEx(NULL, 2) >> 31) return 31;
    Object *proxy = NULL;
    U hr = CoGetInterfaceAndReleaseStream(stream, iid, &proxy);
    U status = 0;
    if (hr || !proxy) status = 32;
    else if (proxy == &instance) status = 33;
    else {
        for (U i = 0; i < 2; ++i) {
            U observed = 0;
            hr = proxy->v->read(proxy, 0x81234567u + i, &observed);
            if (hr || observed != owner) {
                status = hr == 0x8001010e ? 34 : hr ? 35 + i : 37;
                break;
            }
        }
        if (!status) status = check_second(proxy);
        proxy->v->release(proxy);
    }
    CoUninitialize();
    return status;
}

static void pump(void) {
    U msg[12];
    for (U i = 0; i < 32 && PeekMessageW(msg, 0, 0, 0, 1); ++i) {
        TranslateMessage(msg);
        DispatchMessageW(msg);
    }
}

void mainCRTStartup(void) {
    if (CoInitializeEx(NULL, 2) >> 31) ExitProcess(10);
    owner = GetCurrentThreadId();
    void *stream = NULL;
    if (CoMarshalInterThreadInterfaceInStream(iid, &instance, &stream) || !stream)
        ExitProcess(11);
    void *thread = CreateThread(NULL, 0, receive, stream, 0, NULL);
    if (!thread) ExitProcess(12);
    U start = GetTickCount();
    for (;;) {
        pump();
        U wait = WaitForSingleObject(thread, 5);
        if (!wait) break;
        if (wait != 258 || GetTickCount() - start > 20000) ExitProcess(13);
    }
    U status;
    if (!GetExitCodeThread(thread, &status) || !CloseHandle(thread)) ExitProcess(14);
    if (status) ExitProcess(status);
    start = GetTickCount();
    while (__atomic_load_n(&refs, __ATOMIC_RELAXED) != 1 && GetTickCount() - start < 1000)
        pump();
    if (calls != 3) ExitProcess(15);
    if (__atomic_load_n(&refs, __ATOMIC_RELAXED) != 1) ExitProcess(16);
    CoUninitialize();
    ExitProcess(0);
}
