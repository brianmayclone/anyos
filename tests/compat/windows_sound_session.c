// SPDX-License-Identifier: MIT
// The sound session of a program: the device's session manager, a client and
// its services share one volume, and a listener hears of a change on another
// thread. The exit code names the line of the first failed check, 20 stands
// for no sound device. PE32 and PE32+.
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
typedef struct { U a; W b, c; unsigned char d[8]; } Guid;
typedef struct Com { void **v; } Com;
#ifdef _M_IX86
#define STD __stdcall
#else
#define STD
#endif
// A method with the types of its arguments, which decide who cleans the stack
#define T(x) __typeof__(x)
#define M0(o, n) ((U(STD *)(Com *))(o)->v[n])(o)
#define M1(o, n, a) ((U(STD *)(Com *, T(a)))(o)->v[n])(o, a)
#define M2(o, n, a, b) ((U(STD *)(Com *, T(a), T(b)))(o)->v[n])(o, a, b)
#define M3(o, n, a, b, c) ((U(STD *)(Com *, T(a), T(b), T(c)))(o)->v[n])(o, a, b, c)
#define M4(o, n, a, b, c, d) ((U(STD *)(Com *, T(a), T(b), T(c), T(d)))(o)->v[n])(o, a, b, c, d)
#define M6(o, n, a, b, c, d, e, f) \
    ((U(STD *)(Com *, T(a), T(b), T(c), T(d), T(e), T(f)))(o)->v[n])(o, a, b, c, d, e, f)
#define PICK(o, n, a, b, c, d, e, f, m, ...) m
#define CALL(...) PICK(__VA_ARGS__, M6, M5, M4, M3, M2, M1, M0)(__VA_ARGS__)
API H STD CreateEventW(void *, int, int, const W *);
API int STD SetEvent(H);
API U STD WaitForSingleObject(H, U);
API U STD GetCurrentThreadId(void);
API U STD CoInitializeEx(void *, U);
API U STD CoCreateInstance(const Guid *, void *, U, const Guid *, void **);
API void STD CoTaskMemFree(void *);
API __declspec(noreturn) void STD ExitProcess(U);
int _fltused = 1;
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

typedef struct { const void *const *v; int refs, muted; float level; U thread, state; H heard, played; Guid context; } Ear;
static U STD ear_query(Ear *e, const Guid *id, void **out) { (void)id; ++e->refs; *out = e; return 0; }
static U STD ear_retain(Ear *e) { return (U)__atomic_add_fetch(&e->refs, 1, __ATOMIC_SEQ_CST); }
static U STD ear_release(Ear *e) { return (U)__atomic_sub_fetch(&e->refs, 1, __ATOMIC_SEQ_CST); }
static U STD ear_text(Ear *e, const W *text, const Guid *c) { (void)e, (void)text, (void)c; return 0; }
static U STD ear_volume(Ear *e, float level, int mute, const Guid *context) {
    e->level = level, e->muted = mute, e->thread = GetCurrentThreadId();
    if (context) e->context = *context;
    SetEvent(e->heard);
    return 0;
}
static U STD ear_channels(Ear *e, U n, float *levels, U which, const Guid *c) { (void)e, (void)n, (void)levels, (void)which, (void)c; return 0; }
static U STD ear_group(Ear *e, const Guid *g, const Guid *c) { (void)e, (void)g, (void)c; return 0; }
static U STD ear_state(Ear *e, U state) { e->state = state; SetEvent(e->played); return 0; }
static U STD ear_end(Ear *e, U why) { (void)e, (void)why; return 0; }
static const void *const ear_table[] = {ear_query, ear_retain, ear_release, ear_text, ear_text, ear_volume, ear_channels, ear_group, ear_state, ear_end};

void STD mainCRTStartup(void) {
    static const Guid cls = {0xbcde0395, 0xe52f, 0x467c, {0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e}};
    static const Guid list = {0xa95664d2, 0x9614, 0x4f35, {0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6}};
    static const Guid client = {0x1cb9ad4c, 0xdbfa, 0x4c32, {0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2}};
    static const Guid manager = {0xbfa971f1, 0x4d5e, 0x40bb, {0x93, 0x5e, 0x96, 0x70, 0x39, 0xbf, 0xbe, 0xe4}};
    static const Guid volume = {0x87ce5498, 0x68d6, 0x44e5, {0x92, 0x15, 0x6d, 0xa4, 0x7e, 0xf8, 0x83, 0xd8}};
    static const Guid named = {5, 6, 7, {8}}, mine = {9, 9, 9, {9}};
    Com *e = 0, *d = 0, *c = 0, *m = 0, *v = 0, *own = 0, *other = 0, *control = 0;
    CoInitializeEx(0, 0);
    CHECK(!CoCreateInstance(&cls, 0, 23, &list, (void **)&e));
    if (CALL(e, 4, (H)0, (H)0, &d)) ExitProcess(20);
    // The manager comes before any client, as in VLC.
    CHECK(!CALL(d, 3, &manager, (H)23, (void *)0, &m) && m);
    CHECK(!CALL(m, 4, &named, (H)0, &v) && !CALL(m, 4, (const Guid *)0, (H)0, &other) && !CALL(m, 3, &named, (H)0, &control));
    static Ear ear = {.v = ear_table, .refs = 1};
    ear.heard = CreateEventW(0, 0, 0, 0), ear.played = CreateEventW(0, 0, 0, 0);
    CHECK(!CALL(control, 10, &ear) && ear.refs == 2);
    CHECK(!CALL(v, 3, 0.25f, &mine) && !WaitForSingleObject(ear.heard, 3000));
    CHECK(ear.level == 0.25f && !ear.muted && ear.context.a == 9 && ear.thread != GetCurrentThreadId());
    float level = 0;
    int mute = 0;
    CHECK(!CALL(other, 4, &level) && level == 1); // another session
    void *format = 0;
    CHECK(!CALL(d, 3, &client, (H)23, (void *)0, &c) && !CALL(c, 8, &format));
    CHECK(!CALL(c, 3, (H)0, (H)0, (int64_t)0, (int64_t)0, format, &named) && !CALL(c, 14, &volume, &own));
    CHECK(!CALL(own, 4, &level) && level == 0.25f);
    CHECK(!CALL(own, 5, (H)1, (const Guid *)0) && !WaitForSingleObject(ear.heard, 3000) && ear.muted);
    CHECK(!CALL(v, 6, &mute) && mute && CALL(v, 3, 1.5f, (const Guid *)0) == 0x80070057u);
    CHECK(!CALL(c, 10) && !WaitForSingleObject(ear.played, 3000) && ear.state == 1);
    CHECK(!CALL(c, 11) && !WaitForSingleObject(ear.played, 3000) && ear.state == 0);
    CHECK(!CALL(control, 11, &ear) && CALL(control, 11, &ear) == 0x80070490u);
    for (int i = 0; i < 100 && __atomic_load_n(&ear.refs, __ATOMIC_SEQ_CST) != 1; ++i) WaitForSingleObject(ear.heard, 10);
    CHECK(ear.refs == 1);
    ExitProcess(0);
}
