// SPDX-License-Identifier: MIT
// COM between two programs, one of which ends at a bad moment. A client that
// waits for a new object hears at once that the server is gone. It would also
// look again after 100 ms, the middle one of several times shows the difference.
// A server that waits for something else releases the objects of a client that
// is gone within a few seconds.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef unsigned U;
typedef uint16_t W;
typedef struct { U a; W b, c; uint8_t d[8]; } Guid;
typedef struct Object Object;
typedef struct {
    U(__stdcall *query)(Object *, const Guid *, Object **);
    U(__stdcall *add)(Object *);
    U(__stdcall *release)(Object *);
    U(__stdcall *create)(Object *, Object *, const Guid *, Object **);
    U(__stdcall *lock)(Object *, int);
} Vtable;
struct Object { const Vtable *vt; volatile U refs; };
API(U) CoInitializeEx(void *, U);
API(U) CoRegisterClassObject(const Guid *, Object *, U, U, U *);
API(U) CoRevokeClassObject(U);
API(U) CoGetClassObject(const Guid *, U, void *, const Guid *, Object **);
API(U) CoWaitForMultipleHandles(U, U, U, const uintptr_t *, U *);
API(void) Sleep(U);
API(void) ExitProcess(U);
API(U) GetCurrentProcessId(void);
API(W *) GetCommandLineW(void);
API(U) GetModuleFileNameW(uintptr_t, W *, U);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API(uintptr_t) CreateThread(void *, size_t, U(__stdcall *)(void *), void *, U, U *);
API(uintptr_t) CreateEventW(void *, int, int, const W *);
API(int) SetEvent(uintptr_t);
API(U) WaitForSingleObject(uintptr_t, U);
API(int) CloseHandle(uintptr_t);
API(int) QueryPerformanceCounter(uint64_t *);
API(int) QueryPerformanceFrequency(uint64_t *);
API(uintptr_t) GetStdHandle(U);
API(int) WriteFile(uintptr_t, const void *, U, U *, void *);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
enum { ROUNDS = 9, LIMIT = 20, LATE = 5000, PATIENCE = 60000, LOCAL_SERVER = 4, MULTIPLE_USE = 1 };

static uint64_t now(void) {
    uint64_t t;
    QueryPerformanceCounter(&t);
    return t;
}
static U ms(uint64_t from, uint64_t to) {
    uint64_t rate;
    QueryPerformanceFrequency(&rate);
    return to > from ? (U)(to - from) / ((U)rate / 1000) : 0; // far below 2^32
}
static uint64_t ended;
static U __stdcall watch(void *process) {
    WaitForSingleObject((uintptr_t)process, ~0u);
    ended = now();
    return 0;
}
static U middle(const char *what, U *times, U n) {
    char line[160];
    U at = 0;
    for (U i = 1; i < n; ++i)
        for (U k = i; k && times[k] < times[k - 1]; --k) {
            U t = times[k];
            times[k] = times[k - 1], times[k - 1] = t;
        }
    while (what[at]) line[at] = what[at], ++at;
    U shown[3] = {times[n / 2], times[0], times[n - 1]};
    for (U i = 0; i < 3; ++i) {
        U digits = 1;
        for (U v = shown[i]; v >= 10; v /= 10) ++digits;
        for (U d = digits, v = shown[i]; d; --d, v /= 10) line[at + d - 1] = (char)('0' + v % 10);
        at += digits;
        line[at++] = i == 0 ? ' ' : i == 1 ? '-' : '\r';
    }
    line[at++] = '\n';
    WriteFile(GetStdHandle((U)-11), line, at, &at, 0);
    return times[n / 2];
}
// A class of its own for each round, so that no old server is asked.
static Guid class = {0, 0x5a31, 0x4c07, {0xb2, 0x4e, 0x19, 0x83, 0x6d, 0xf0, 0x27, 0}};
static const Guid unknown = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, factory = {1, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
static int same(const Guid *x, const Guid *y) {
    for (U i = 0; i < sizeof *x; ++i)
        if (((const uint8_t *)x)[i] != ((const uint8_t *)y)[i]) return 0;
    return 1;
}
static int dying; // This server ends while it makes an object.
static uintptr_t unused;
static uint64_t released;
static const Vtable methods;
static Object server = {&methods, 1}, item = {&methods, 1};
static U __stdcall query(Object *o, const Guid *id, Object **out) {
    *out = 0;
    if (!same(id, &unknown) && !(o == &server && same(id, &factory))) return 0x80004002;
    __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED);
    *out = o;
    return 0;
}
static U __stdcall add(Object *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }
static U __stdcall release(Object *o) {
    U left = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (o == &item && left == 1) {
        released = now();
        SetEvent(unused);
    }
    return left;
}
static U __stdcall create(Object *o, Object *outer, const Guid *id, Object **out) {
    (void)o;
    *out = 0;
    if (outer) return 0x80040110;
    if (dying) {
        Sleep(60);
        ExitProcess(0);
    }
    return query(&item, id, out);
}
static U __stdcall lock(Object *o, int on) { (void)o, (void)on; return 0; }
static const Vtable methods = {query, add, release, create, lock};

static U offer(void) {
    U cookie;
    CHECK(!CoRegisterClassObject(&class, &server, LOCAL_SERVER, MULTIPLE_USE, &cookie));
    return cookie;
}
static Object *connect(void) {
    Object *made = 0;
    for (U tries = 0; CoGetClassObject(&class, LOCAL_SERVER, 0, &factory, &made); ++tries) {
        CHECK(tries < 1500);
        Sleep(20);
    }
    CHECK(made);
    return made;
}
static uintptr_t start(const W *program, W role, U round, uintptr_t *thread) {
    static W line[400];
    static U startup[26];
    struct { uintptr_t process, thread; U pid, tid; } child;
    U at = 0;
    line[at++] = '"';
    for (U i = 0; program[i]; ++i) line[at++] = program[i];
    line[at++] = '"', line[at++] = ' ', line[at++] = '#', line[at++] = role;
    for (U i = 0; i < 8; ++i) line[at++] = L"0123456789abcdef"[class.a >> (28 - 4 * i) & 15];
    line[at++] = (W)('a' + round), line[at] = 0;
    startup[0] = sizeof(void *) == 8 ? 104 : 68;
    CHECK(CreateProcessW(program, line, 0, 0, 0, 0, 0, 0, startup, &child));
    CHECK(*thread = CreateThread(0, 0, watch, (void *)child.process, 0, 0));
    CloseHandle(child.thread);
    return child.process;
}

void mainCRTStartup(void) {
    static W program[300];
    static U servers[ROUNDS], clients[ROUNDS];
    W *given = GetCommandLineW();
    U n = 0, index;
    uintptr_t thread, process;
    while (given[n]) ++n;
    CHECK(!CoInitializeEx(0, 2));
    CHECK(unused = CreateEventW(0, 0, 0, 0));
    if (n > 11 && given[n - 11] == '#') { // #(role)(id)(round)
        for (U i = n - 9; i < n - 1; ++i)
            class.a = class.a << 4 | (given[i] <= '9' ? given[i] - '0' : given[i] - 'a' + 10);
        class.d[7] = (uint8_t)given[n - 1];
        if (given[n - 10] == 's') {
            dying = 1;
            offer();
            CoWaitForMultipleHandles(0, PATIENCE, 1, &unused, &index);
            ExitProcess(1);
        }
        Object *made = connect(), *object = 0;
        CHECK(!made->vt->create(made, 0, &unknown, &object) && object);
        Sleep(60); // The server is asleep again. Nothing is released.
        ExitProcess(0);
    }
    class.a = GetCurrentProcessId();
    CHECK(GetModuleFileNameW(0, program, 300));
    for (U round = 0; round < ROUNDS; ++round) {
        class.d[7] = (uint8_t)('a' + round);
        process = start(program, 's', round, &thread);
        Object *made = connect(), *object = 0;
        CHECK(made->vt->create(made, 0, &unknown, &object) >> 31 && !object);
        uint64_t back = now();
        CHECK(!WaitForSingleObject(thread, 20000));
        servers[round] = ms(ended, back);
        made->vt->release(made);
        CloseHandle(thread), CloseHandle(process);
    }
    for (U round = 0; round < ROUNDS; ++round) {
        class.d[7] = (uint8_t)('A' + round);
        U cookie = offer();
        process = start(program, 'c', round + 'A' - 'a', &thread);
        CHECK(!CoWaitForMultipleHandles(0, PATIENCE, 1, &unused, &index) && item.refs == 1);
        CHECK(!WaitForSingleObject(thread, 20000));
        clients[round] = ms(ended, released);
        CHECK(!CoRevokeClassObject(cookie));
        CloseHandle(thread), CloseHandle(process);
    }
    U a = middle("end of the server while it makes an object, ms: ", servers, ROUNDS);
    U b = middle("end of a client that holds an object, ms: ", clients, ROUNDS);
    ExitProcess((a >= LIMIT) + 2 * (b >= LATE));
}
