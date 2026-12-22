// SPDX-License-Identifier: MIT
// PE32, two independent STAs. The owner pumps messages while the receiver
// invokes dual and IUnknown-based interfaces from the EXE's TYPELIB.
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
typedef struct Provider Provider;
struct Provider {
    const struct ServiceTable {
        U (__stdcall *query)(Object *, const uint8_t *, Object **);
        U (__stdcall *add)(Object *);
        U (__stdcall *release)(Object *);
        U (__stdcall *service)(Provider *, const uint8_t *, const uint8_t *, Object **);
        U (__stdcall *reg)(Provider *, const uint8_t *, const uint8_t *, Object *, U *);
        U (__stdcall *revoke)(Provider *, U);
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
static const uint8_t provider_iid[16] = {0x53, 0x57, 0x58, 0x45, [8]=0xc0, [15]=0x46};
static const uint8_t service_id[16] = {0x54, 0x57, 0x58, 0x45, [8]=0xc0, [15]=0x46};
static const uint8_t unknown[16] = {[8]=0xc0, [15]=0x46};
static U owner, calls, refs = 1;
static Provider provider;
static U service_calls, registrations, revoked, client, client_refs = 1, wrong_thread;
static Object callback, *registered;

static int same_id(const uint8_t *a, const uint8_t *b) {
    if (!a || !b) return 0;
    for (U i = 0; i < 16; ++i)
        if (a[i] != b[i]) return 0;
    return 1;
}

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
    if (same_id(id, other)) *out = &second;
    else if (same_id(id, provider_iid)) *out = (Object *)&provider;
    else if (same_id(id, iid) || same_id(id, unknown)) *out = &instance;
    else return 0x80004002;
    add(*out);
    return 0;
}
static U __stdcall read_on_owner(Object *o, U value, U *out);
static const struct VTable methods = {query, add, release, {NULL}, read_on_owner};
static Object instance = { &methods }, second = { &methods };

static U __stdcall read_on_owner(Object *o, U value, U *out) {
    if (o != (calls >= 2 ? &second : &instance) || !out) return 0x80004003;
    if (GetCurrentThreadId() != owner) return 0x8001010e;
    if (value != 0x81234567u + calls) return 0x80070057;
    ++calls;
    *out = GetCurrentThreadId();
    return 0;
}

static U __stdcall callback_add(Object *o) {
    if (GetCurrentThreadId() != client || o != &callback) wrong_thread = 1;
    return __atomic_add_fetch(&client_refs, 1, __ATOMIC_RELAXED);
}
static U __stdcall callback_release(Object *o) {
    if (GetCurrentThreadId() != client || o != &callback) wrong_thread = 1;
    return __atomic_sub_fetch(&client_refs, 1, __ATOMIC_RELAXED);
}
static U __stdcall callback_query(Object *o, const uint8_t *id, Object **out) {
    *out = NULL;
    if (!same_id(id, unknown)) return 0x80004002;
    callback_add(o);
    *out = o;
    return 0;
}
static const struct VTable callback_table = {callback_query, callback_add, callback_release, {NULL}, NULL};
static Object callback = {&callback_table};

static U __stdcall service(Provider *p, const uint8_t *sid, const uint8_t *id, Object **out) {
    if (GetCurrentThreadId() != owner || p != &provider) return 0x8001010e;
    if (!out) return 0x80004003;
    *out = NULL;
    ++service_calls;
    if (!same_id(sid, service_id)) return 0x80004002;
    return query(&instance, id, out);
}
static U __stdcall reg(Provider *p, const uint8_t *sid, const uint8_t *id, Object *obj, U *cookie) {
    if (GetCurrentThreadId() != owner || p != &provider) return 0x8001010e;
    if (!same_id(sid, other) || !same_id(id, unknown) || !obj || obj == &callback ||
        !cookie || registered) return 0x80070057;
    obj->v->add(obj);
    registered = obj;
    *cookie = 0x805a1203;
    ++registrations;
    return 0;
}
static U __stdcall revoke(Provider *p, U cookie) {
    if (GetCurrentThreadId() != owner || p != &provider) return 0x8001010e;
    if (cookie != 0x805a1203 || !registered) return 0x80070057;
    registered->v->release(registered);
    registered = NULL;
    ++revoked;
    return 0;
}
static const struct ServiceTable services = {query, add, release, service, reg, revoke};
static Provider provider = {&services};

static U check_services(Object *proxy) {
    Object *view = NULL, *result = NULL;
    if (proxy->v->query(proxy, provider_iid, &view) || !view || view == (Object *)&provider) return 50;
    Provider *p = (Provider *)view;
    U status = 0, observed = 0, cookie = 0;
    if (p->v->service(p, service_id, unknown, &result) || !result ||
        result == &instance || result == &second) status = 51;
    if (!status) {
        Object *identity = NULL;
        if (result->v->query(result, unknown, &identity) || identity != result) status = 52;
        if (identity) identity->v->release(identity);
        result->v->release(result);
        result = NULL;
    }
    if (!status) {
        if (p->v->service(p, service_id, other, &result) || !result ||
            result == &instance || result == &second) status = 53;
        else {
            if (result->v->read(result, 0x8123456a, &observed) || observed != owner) status = 54;
            result->v->release(result);
        }
    }
    // The result must be cleared on failure and the service ID must not
    // be used as the IID for a returned interface.
    result = (Object *)1;
    if (!status && (p->v->service(p, iid, other, &result) != 0x80004002 || result)) status = 55;
    if (!status && (p->v->reg(p, other, unknown, &callback, &cookie) ||
                    cookie != 0x805a1203 || client_refs < 2)) status = 56;
    if (!status && p->v->revoke(p, cookie)) status = 57;
    p->v->release(view);
    return status;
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
    client = GetCurrentThreadId();
    if (client == owner) return 30;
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
        if (!status) status = check_services(proxy);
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
    if (calls != 4) ExitProcess(15);
    if (__atomic_load_n(&refs, __ATOMIC_RELAXED) != 1) ExitProcess(16);
    if (service_calls != 3 || registrations != 1 || revoked != 1 || registered) ExitProcess(58);
    if (wrong_thread || __atomic_load_n(&client_refs, __ATOMIC_RELAXED) != 1) ExitProcess(59);
    CoUninitialize();
    ExitProcess(0);
}
