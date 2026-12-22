// SPDX-License-Identifier: MIT
// PE32, two independent STAs. The owner pumps messages while the receiver
// invokes dual and IUnknown-based interfaces from the EXE's TYPELIB.
#include <stdint.h>
#include <stddef.h>

typedef uint32_t U;
typedef struct {
    uint16_t vt, reserved[3];
    int32_t value;
    U high;
} Variant;
typedef struct {
    Variant *args;
    U *named;
    U count, named_count;
} Params;
_Static_assert(sizeof(Variant) == 16 && sizeof(Params) == 16, "PE32 Automation ABI");
typedef struct Object Object;
struct Object {
    const struct VTable {
        U (__stdcall *query)(Object *, const uint8_t *, Object **);
        U (__stdcall *add)(Object *);
        U (__stdcall *release)(Object *);
        void *count, *info;
        U (__stdcall *names)(Object *, const uint8_t *, const uint16_t **, U, U, U *);
        U (__stdcall *invoke)(Object *, U, const uint8_t *, U, uint16_t, Params *, Variant *, void *, U *);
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
API uint16_t *SysAllocStringLen(const uint16_t *, U);
API U SysStringLen(const uint16_t *);
API void SysFreeString(uint16_t *);
API U CoInitializeEx(void *, U);
API void CoUninitialize(void);
API U CoMarshalInterThreadInterfaceInStream(const uint8_t *, Object *, void **);
API U CoGetInterfaceAndReleaseStream(void *, const uint8_t *, Object **);
typedef struct Stream Stream;
struct Stream {
    const struct StreamTable {
        void *query, *add;
        U (__stdcall *release)(Stream *);
        void *read, *write;
        U (__stdcall *seek)(Stream *, int64_t, U, uint64_t *);
    } *v;
};
API U CreateStreamOnHGlobal(void *, int, Stream **);
API U CoMarshalInterface(Stream *, const uint8_t *, Object *, U, void *, U);
API U CoUnmarshalInterface(Stream *, const uint8_t *, Object **);
API U CoReleaseMarshalData(Stream *);
API void Sleep(U);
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
static const uint8_t dispatch[16] = {0, 4, 2, [8]=0xc0, [15]=0x46};
static const uint8_t iid_null[16] = {0};
static U lookups, invocations, result_releases;
static int32_t *client_number;
static uint16_t **client_string;
static U owner, calls, refs = 1, testing_table, foreign_ref;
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
    if (testing_table && GetCurrentThreadId() != owner) __atomic_store_n(&foreign_ref, 1, __ATOMIC_RELAXED);
    (void)o;
    return __atomic_add_fetch(&refs, 1, __ATOMIC_RELAXED);
}
static U __stdcall release(Object *o) {
    if (testing_table && GetCurrentThreadId() != owner) __atomic_store_n(&foreign_ref, 1, __ATOMIC_RELAXED);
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
    else if (same_id(id, iid) || same_id(id, unknown) || same_id(id, dispatch)) *out = &instance;
    else return 0x80004002;
    add(*out);
    return 0;
}
static U __stdcall read_on_owner(Object *o, U value, U *out);
static U __stdcall names_on_owner(Object *o, const uint8_t *id, const uint16_t **names,
                                  U count, U locale, U *out) {
    if (GetCurrentThreadId() != owner || o != &instance) return 0x8001010e;
    if (!same_id(id, iid_null) || count != 1 || !names || !names[0] || !out || locale != 0x409)
        return 0x80070057;
    ++lookups;
    const uint16_t *name = names[0];
    if (name[0] != 'R' || name[1] != 'e' || name[2] != 'a' || name[3] != 'd' || name[4]) {
        *out = UINT32_MAX;
        return 0x80020006; // DISP_E_UNKNOWNNAME
    }
    *out = 42;
    return 0;
}
static U __stdcall result_release(Object *o) {
    if (GetCurrentThreadId() != owner) wrong_thread = 1;
    ++result_releases;
    return release(o);
}
static const struct VTable result_table = {.query = query, .add = add, .release = result_release};
static Object returned = {&result_table};
static U __stdcall invoke_on_owner(Object *o, U member, const uint8_t *id, U locale,
                                    uint16_t flags, Params *params, Variant *out,
                                    void *exception, U *arg_error) {
    (void)exception;
    (void)arg_error;
    if (GetCurrentThreadId() != owner || o != &instance) return 0x8001010e;
    ++invocations;
    if (member == 44 || member == 45) {
        if (flags != 3 || !params || params->count != 2 || !params->args ||
            params->args[0].vt != 0x4003 || params->args[1].vt != 0x4008)
            return 0x80070057;
        int32_t *number = (int32_t *)(uintptr_t)params->args[0].value;
        uint16_t **text = (uint16_t **)(uintptr_t)params->args[1].value;
        if (!number || !text || number == client_number || text == client_string ||
            *text == *client_string || *number != -9 || SysStringLen(*text) != 3 ||
            (*text)[0] != 'a' || (*text)[1] || (*text)[2] != 'b')
            return 0x80070057;
        *number = 18;
        SysFreeString(*text);
        *text = SysAllocStringLen(L"x\0y", 3);
        if (!*text) return 0x8007000e;
        return member == 44 ? 0 : 0x80004005;
    }
    if (!same_id(id, iid_null) || member != 42 || locale != 0x409 || flags != 1 ||
        !params || params->count != 1 || params->named_count || !params->args ||
        params->args[0].vt != 3 || !out)
        return 0x80070057;
    if (params->args[0].value == 1) {
        add(&returned);
        *out = (Variant){.vt = 13, .value = (int32_t)(uintptr_t)&returned};
        return 0;
    }
    if (params->args[0].value != -1234567) return 0x80070057;
    *out = (Variant){.vt = 3, .value = (int32_t)GetCurrentThreadId()};
    return 0;
}
static const struct VTable methods = {
    query, add, release, NULL, NULL, names_on_owner, invoke_on_owner, read_on_owner
};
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
static const struct VTable callback_table = {
    .query = callback_query, .add = callback_add, .release = callback_release
};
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

static U check_dispatch(Object *proxy) {
    Object *view = NULL, *first = NULL, *second_id = NULL;
    if (proxy->v->query(proxy, dispatch, &view) || !view || view == &instance || view == &second)
        return 60;
    const uint16_t *name = L"Missing";
    U status = 0, member = 0;
    Variant arg = {.vt = 3, .value = -1234567}, result = {0};
    Params params = {.args = &arg, .count = 1};
    if (proxy->v->query(proxy, unknown, &first) || !first ||
        view->v->query(view, unknown, &second_id) || first != second_id) status = 61;
    else if (view->v->names(view, iid_null, &name, 1, 0x409, &member) != 0x80020006 ||
             member != UINT32_MAX) status = 62;
    name = L"Read";
    if (!status && (view->v->names(view, iid_null, &name, 1, 0x409, &member) || member != 42))
        status = 63;
    if (!status && view->v->invoke(view, member, iid_null, 0x409, 1, &params, &result, NULL, NULL))
        status = 64;
    if (!status && (result.vt != 3 || (U)result.value != owner)) status = 65;
    // A failed call must discard edits. A successful one transfers the
    // replacement BSTR with its full length, including embedded NULs.
    int32_t number = -9;
    uint16_t *text = SysAllocStringLen(L"a\0b", 3);
    client_number = &number;
    client_string = &text;
    Variant refs_in[] = {
        {.vt = 0x4003, .value = (int32_t)(uintptr_t)&number},
        {.vt = 0x4008, .value = (int32_t)(uintptr_t)&text}
    };
    Params pair = {.args = refs_in, .count = 2};
    if (!status && (!text || view->v->invoke(view, 45, iid_null, 0x409, 3, &pair, NULL, NULL, NULL)
        != 0x80004005 || number != -9 || SysStringLen(text) != 3 || text[0] != 'a' ||
        text[1] || text[2] != 'b')) status = 71;
    if (!status && (view->v->invoke(view, 44, iid_null, 0x409, 3, &pair, NULL, NULL, NULL)
        || number != 18 || SysStringLen(text) != 3 || text[0] != 'x' ||
        text[1] || text[2] != 'y')) status = 72;
    SysFreeString(text);
    client_number = NULL;
    client_string = NULL;
    Variant null_ref = {.vt = 0x4008};
    params.args = &null_ref;
    if (!status && view->v->invoke(view, member, iid_null, 0x409, 1, &params, NULL, NULL, NULL)
        != 0x80004003) status = 73;
    // Neither raw interfaces nor BYREF interfaces may reach the owner.
    Variant unsupported[] = {
        {.vt = 9, .value = (int32_t)(uintptr_t)view},
        {.vt = 13, .value = (int32_t)(uintptr_t)&callback},
        {.vt = 0x400d, .value = (int32_t)(uintptr_t)&view}
    };
    for (U i = 0; !status && i < 3; ++i) {
        params.args = &unsupported[i];
        if (view->v->invoke(view, member, iid_null, 0x409, 1, &params, NULL, NULL, NULL)
            != 0x80004001) status = 67 + i;
    }
    // A successful owner call returning VT_UNKNOWN must release it locally.
    arg.value = 1;
    params.args = &arg;
    result = (Variant){0};
    if (!status && (view->v->invoke(view, member, iid_null, 0x409, 1, &params, &result, NULL, NULL)
        != 0x80004001 || result.vt || result.value || result.high)) status = 70;
    if (second_id) second_id->v->release(second_id);
    if (first) first->v->release(first);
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
        if (!status) status = check_dispatch(proxy);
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

// Exchange exclusive access to the stream cursor. The second pass tears
// down the owner apartment with both proxies still held by the client.
typedef struct {
    Stream *stream;
    U disconnect, stage;
} TableTest;

static U __stdcall read_table(void *arg) {
    TableTest *t = arg;
    if (GetCurrentThreadId() == owner || CoInitializeEx(NULL, 2) >> 31) return 80;
    Object *proxy[2] = {NULL, NULL};
    Stream *s = t->stream;
    U status = 0;
    for (U i = 0; i < 2; ++i) {
        if (s->v->seek(s, 0, 0, NULL) || CoUnmarshalInterface(s, iid, &proxy[i]) ||
            !proxy[i] || proxy[i] == &instance) {
            status = 81 + i;
            goto done;
        }
    }
    Object *a = NULL, *b = NULL;
    if (proxy[0]->v->query(proxy[0], unknown, &a) ||
        proxy[1]->v->query(proxy[1], unknown, &b) || !a || a != b) status = 98;
    if (a) a->v->release(a);
    if (b) b->v->release(b);
    if (status) goto done;
    __atomic_store_n(&t->stage, 1, __ATOMIC_RELEASE);
    U start = GetTickCount();
    while (__atomic_load_n(&t->stage, __ATOMIC_ACQUIRE) != 2) {
        if (GetTickCount() - start > 10000) { status = 83; goto done; }
        Sleep(1);
    }
    if (!t->disconnect) {
        Object *stale = &instance;
        if (s->v->seek(s, 0, 0, NULL) || !(CoUnmarshalInterface(s, iid, &stale) >> 31) ||
            stale) { status = 84; goto done; }
    }
    for (U i = 0; i < 2; ++i) {
        U observed = 0;
        U hr = proxy[i]->v->read(proxy[i], 0x81234567u + i, &observed);
        if (t->disconnect ? !(hr >> 31) : (hr || observed != owner)) {
            status = (t->disconnect ? 87 : 85) + i;
            break;
        }
        // The second proxy must remain usable after the first Release.
        proxy[i]->v->release(proxy[i]);
        proxy[i] = NULL;
    }
done:
    for (U i = 0; i < 2; ++i)
        if (proxy[i]) proxy[i]->v->release(proxy[i]);
    CoUninitialize();
    return status;
}

static void strong_table(U disconnect) {
    testing_table = 1;
    calls = 0;
    TableTest t = {.disconnect = disconnect};
    if (CreateStreamOnHGlobal(NULL, 1, &t.stream) || !t.stream ||
        CoMarshalInterface(t.stream, iid, &instance, 3 /* INPROC */, NULL, 1 /* TABLESTRONG */) ||
        __atomic_load_n(&refs, __ATOMIC_RELAXED) != 2) ExitProcess(90);
    void *thread = CreateThread(NULL, 0, read_table, &t, 0, NULL);
    if (!thread) ExitProcess(91);
    U start = GetTickCount();
    for (;;) {
        if (__atomic_load_n(&t.stage, __ATOMIC_ACQUIRE) == 1) {
            if (disconnect) {
                t.stream->v->release(t.stream);
                CoUninitialize();
                if (__atomic_load_n(&refs, __ATOMIC_RELAXED) != 1) ExitProcess(92);
            } else if (t.stream->v->seek(t.stream, 0, 0, NULL) ||
                       CoReleaseMarshalData(t.stream) ||
                       __atomic_load_n(&refs, __ATOMIC_RELAXED) < 2) ExitProcess(93);
            __atomic_store_n(&t.stage, 2, __ATOMIC_RELEASE);
        }
        if (!disconnect || __atomic_load_n(&t.stage, __ATOMIC_RELAXED) != 2) pump();
        U wait = WaitForSingleObject(thread, 5);
        if (!wait) break;
        if (wait != 258 || GetTickCount() - start > 20000) ExitProcess(94);
    }
    U status;
    if (!GetExitCodeThread(thread, &status) || !CloseHandle(thread)) ExitProcess(95);
    if (status) ExitProcess(status);
    if (!disconnect) {
        t.stream->v->release(t.stream);
        start = GetTickCount();
        while (__atomic_load_n(&refs, __ATOMIC_RELAXED) != 1 && GetTickCount() - start < 1000)
            pump();
    }
    if (calls != (disconnect ? 0u : 2u)) ExitProcess(96);
    if (__atomic_load_n(&refs, __ATOMIC_RELAXED) != 1 ||
        __atomic_load_n(&foreign_ref, __ATOMIC_RELAXED)) ExitProcess(97);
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
    if (lookups != 2 || invocations != 4) ExitProcess(66);
    if (result_releases != 1) ExitProcess(71);
    strong_table(0);
    strong_table(1); // also calls CoUninitialize on the owner
    ExitProcess(0);
}
