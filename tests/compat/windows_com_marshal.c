// SPDX-License-Identifier: MIT
// PE32 in-process COM probe. Each failure returns a distinct process code.
// MTA handoff uses a shared apartment. STA objects have no cross-apartment
// proxy in WXE yet, so direct cross-apartment calls must be rejected.
#include <stdint.h>
#include <stddef.h>

typedef uint32_t U;
typedef struct Object Object;
typedef struct Stream Stream;
typedef struct {
    U (__stdcall *query)(Object *, const uint8_t *, void **);
    U (__stdcall *add)(Object *);
    U (__stdcall *release)(Object *);
} UnknownVtbl;
struct Object {
    const UnknownVtbl *fn;
    U refs;
};
typedef struct {
    void *query;
    U (__stdcall *add)(Stream *);
    U (__stdcall *release)(Stream *);
    void *read, *write;
    U (__stdcall *seek)(Stream *, int64_t, U, uint64_t *);
} StreamVtbl;
struct Stream { const StreamVtbl *fn; };

#define IMPORT __declspec(dllimport)
#define COM IMPORT U __stdcall
COM CoInitializeEx(void *, U);
IMPORT void __stdcall CoUninitialize(void);
COM CreateStreamOnHGlobal(void *, int, Stream **);
COM CoMarshalInterface(Stream *, const uint8_t *, Object *, U, void *, U);
COM CoUnmarshalInterface(Stream *, const uint8_t *, Object **);
COM CoReleaseMarshalData(Stream *);
COM CoMarshalInterThreadInterfaceInStream(const uint8_t *, Object *, Stream **);
COM CoGetInterfaceAndReleaseStream(Stream *, const uint8_t *, Object **);
IMPORT void *__stdcall CreateThread(void *, U, U (__stdcall *)(void *), void *, U, U *);
IMPORT U __stdcall WaitForSingleObject(void *, U);
IMPORT int __stdcall GetExitCodeThread(void *, U *);
IMPORT int __stdcall CloseHandle(void *);
IMPORT __declspec(noreturn) void __stdcall ExitProcess(U);

enum { INPROC = 3, NORMAL = 0, STRONG = 1 };
static const uint8_t unknown[16] = {[8] = 0xc0, [15] = 0x46};
static const uint8_t other[16] = {0x7d, 0x22, 0x61, 0x44, [8] = 0xc0, [15] = 0x46};

static U __stdcall add(Object *o) { return ++o->refs; }
static U __stdcall release(Object *o) {
    if (!o->refs) ExitProcess(90);
    return --o->refs;
}
static int uninit_in_query;
static U __stdcall query(Object *o, const uint8_t *iid, void **out) {
    if (!out) return 0x80004003;
    *out = NULL;
    for (U i = 0; i < 16; ++i)
        if (iid[i] != unknown[i]) return 0x80004002;
    *out = o;
    add(o);
    if (uninit_in_query) {
        uninit_in_query = 0;
        CoUninitialize();
    }
    return 0;
}
static const UnknownVtbl vtable = { query, add, release };
static Object instance = { &vtable, 1 };

static U rewind_stream(Stream *s) { return s->fn->seek(s, 0, 0, NULL); }
static int failed(U hr) { return (int32_t)hr < 0; }

static U ordinary(void) {
    Stream *s = NULL;
    Object *got = NULL;
    if (CreateStreamOnHGlobal(NULL, 1, &s) || !s) return 10;
    if (CoMarshalInterface(s, unknown, &instance, INPROC, NULL, NORMAL)) return 11;
    if (instance.refs != 2 || rewind_stream(s)) return 12;
    if (CoUnmarshalInterface(s, unknown, &got) || got != &instance) return 13;
    if (instance.refs != 2 || got->fn->release(got) != 1) return 14;
    got = NULL;
    if (rewind_stream(s) || !failed(CoUnmarshalInterface(s, unknown, &got)) || got) return 15;
    if (instance.refs != 1 || s->fn->release(s)) return 16;
    return 0;
}

static U release_unread(void) {
    Stream *s = NULL;
    Object *got = NULL;
    if (CreateStreamOnHGlobal(NULL, 1, &s) || !s) return 20;
    if (CoMarshalInterface(s, unknown, &instance, INPROC, NULL, NORMAL)) return 21;
    if (instance.refs != 2 || rewind_stream(s) || CoReleaseMarshalData(s)) return 22;
    if (instance.refs != 1 || rewind_stream(s)) return 23;
    if (!failed(CoUnmarshalInterface(s, unknown, &got)) || got) return 24;
    if (instance.refs != 1 || s->fn->release(s)) return 25;
    return 0;
}

static U strong_table(void) {
    Stream *s = NULL;
    Object *a = NULL, *b = NULL;
    if (CreateStreamOnHGlobal(NULL, 1, &s) || !s) return 30;
    if (CoMarshalInterface(s, unknown, &instance, INPROC, NULL, STRONG)) return 31;
    if (instance.refs != 2 || rewind_stream(s)) return 32;
    if (CoUnmarshalInterface(s, unknown, &a) || a != &instance || instance.refs != 3) return 33;
    if (rewind_stream(s) || CoUnmarshalInterface(s, unknown, &b) || b != &instance) return 34;
    if (instance.refs != 4 || rewind_stream(s) || CoReleaseMarshalData(s)) return 35;
    if (instance.refs != 3 || a->fn->release(a) != 2 || b->fn->release(b) != 1) return 36;
    a = NULL;
    if (rewind_stream(s) || !failed(CoUnmarshalInterface(s, unknown, &a)) || a) return 37;
    if (instance.refs != 1 || s->fn->release(s)) return 38;
    return 0;
}

static U __stdcall receive(void *arg) {
    Stream *s = arg;
    Object *got = NULL;
    if (failed(CoInitializeEx(NULL, 0))) return 50;
    U hr = CoGetInterfaceAndReleaseStream(s, unknown, &got);
    if (hr || got != &instance) return 51;
    if (instance.refs != 2 || got->fn->release(got) != 1) return 52;
    CoUninitialize();
    return 0;
}

static U handoff(void) {
    Stream *s = NULL;
    if (CoMarshalInterThreadInterfaceInStream(unknown, &instance, &s) || !s) return 40;
    // Keep an extra stream reference to verify consumption without using
    // an invalid pointer once the receiver releases the original.
    if (instance.refs != 2 || s->fn->add(s) != 2) return 41;
    void *thread = CreateThread(NULL, 0, receive, s, 0, NULL);
    if (!thread) return 42;
    if (WaitForSingleObject(thread, 10000)) return 43;
    U status = 0;
    if (!GetExitCodeThread(thread, &status) || !CloseHandle(thread)) return 44;
    if (status) return status;
    if (instance.refs != 1 || s->fn->release(s)) return 45;
    return 0;
}

static U rejected(void) {
    Stream *s = NULL;
    if (CreateStreamOnHGlobal(NULL, 1, &s) || !s) return 60;
    if (!failed(CoMarshalInterface(s, other, &instance, INPROC, NULL, NORMAL))) return 61;
    if (instance.refs != 1 || s->fn->release(s)) return 62;
    if (CoMarshalInterThreadInterfaceInStream(unknown, &instance, &s) || !s) return 63;
    if (s->fn->add(s) != 2) return 64;
    Object *got = NULL;
    if (!failed(CoGetInterfaceAndReleaseStream(s, other, &got)) || got) return 65;
    if (s->fn->release(s) || instance.refs != 1) return 66;
    return 0;
}

static U __stdcall reject_foreign_sta(void *arg) {
    Object *got = NULL;
    if (failed(CoInitializeEx(NULL, 0))) return 70;
    U hr = CoUnmarshalInterface(arg, unknown, &got);
    CoUninitialize();
    return failed(hr) && !got ? 0 : 71;
}

static U apartment_boundary(void) {
    Stream *s = NULL;
    if (CoMarshalInterThreadInterfaceInStream(unknown, &instance, &s) || !s) return 72;
    void *thread = CreateThread(NULL, 0, reject_foreign_sta, s, 0, NULL);
    if (!thread) return 73;
    if (WaitForSingleObject(thread, 10000)) return 74;
    U status = 0;
    if (!GetExitCodeThread(thread, &status) || !CloseHandle(thread)) return 75;
    if (status) return status;
    // The failed cross-apartment attempt must not consume the one-shot key.
    if (instance.refs != 2 || rewind_stream(s)) return 76;
    Object *got = NULL;
    if (CoUnmarshalInterface(s, unknown, &got) || got != &instance) return 77;
    if (got->fn->release(got) != 1 || s->fn->release(s)) return 78;
    return 0;
}

// Execute last. QueryInterface tears down the only STA while the new
// reference is being acquired, before the marshaler can publish its key.
static U reentrant_shutdown(void) {
    Stream *s = NULL;
    if (CreateStreamOnHGlobal(NULL, 1, &s) || !s) return 80;
    uninit_in_query = 1;
    U hr = CoMarshalInterface(s, unknown, &instance, INPROC, NULL, NORMAL);
    if (uninit_in_query) return 81;
    if (!failed(hr)) return 82;
    if (instance.refs != 1 || s->fn->release(s)) return 83;
    return 0;
}

void mainCRTStartup(void) {
    if (failed(CoInitializeEx(NULL, 0))) ExitProcess(1);
    U status = ordinary();
    if (!status) status = release_unread();
    if (!status) status = strong_table();
    if (!status) status = handoff();
    if (!status) status = rejected();
    // Pending table references must not survive the last apartment owner.
    Stream *pending = NULL;
    if (!status && (CreateStreamOnHGlobal(NULL, 1, &pending) ||
                    CoMarshalInterface(pending, unknown, &instance, INPROC, NULL, STRONG)))
        status = 88;
    if (pending) pending->fn->release(pending);
    if (!status && instance.refs != 2) status = 89;
    CoUninitialize();
    if (!status && instance.refs != 1) status = 91;
    if (status) ExitProcess(status);
    if (failed(CoInitializeEx(NULL, 2))) ExitProcess(79);
    status = apartment_boundary();
    if (!status) status = reentrant_shutdown();
    ExitProcess(status);
}
