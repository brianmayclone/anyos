// SPDX-License-Identifier: MIT
// Plays four seconds of a 480 Hz tone through WASAPI the way games do: shared
// mode, mix format, events and the shortest buffer. The recording of the guest
// must not have holes. Also checks fibers and CRT calls of the same programs.
// Exits with 0, or 20 without a sound device.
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
API __declspec(noreturn) void STD ExitProcess(U);
API H STD CreateEventW(void *, int, int, const W *);
API U STD WaitForSingleObject(H, U);
API U STD CoInitializeEx(void *, U);
API U STD CoCreateInstance(const Guid *, void *, U, const Guid *, void **);
API void STD CoTaskMemFree(void *);
API void *STD ConvertThreadToFiber(void *);
API void *STD CreateFiber(H, void(STD *)(void *), void *);
API void STD SwitchToFiber(void *);
API void STD DeleteFiber(void *);
API int STD ConvertFiberToThread(void);
API int STD IsThreadAFiber(void);
API int sprintf(char *, const char *, ...);
API int strcmp(const char *, const char *);

int _fltused = 1;
static void *home;
static int turns;
static void STD other(void *data) {
    for (;; SwitchToFiber(home)) turns += *(int *)data;
}
static int fibers(void) {
    int step = 7;
    if (IsThreadAFiber() || !(home = ConvertThreadToFiber(0)) || !IsThreadAFiber()) return 0;
    void *f = CreateFiber(65536, other, &step);
    if (!f) return 0;
    SwitchToFiber(f);
    step = 5;
    SwitchToFiber(f);
    DeleteFiber(f);
    return turns == 12 && ConvertFiberToThread() && !IsThreadAFiber();
}
static float sine(U n) { // 480 Hz at 48 kHz repeats every 100 frames
    float x = (float)(n % 100) / 50 - 1; // Parabola through the zeros of a sine
    return 4 * x * (1 - (x < 0 ? -x : x)) * 0.5f;
}
// The session of the client: 0 stopped, 1 playing, and what a mixer shows for it
static int session_state(Com *s) {
    U state = 9;
    return CALL(s, 3, &state) ? -1 : (int)state;
}
static int session_texts(Com *s) {
    static const W name[] = {'T', 'o', 'n', 0};
    static const Guid group = {1, 2, 3, {4}};
    W *text = 0;
    Guid now = {9, 9, 9, {9}};
    if (CALL(s, 4, &text) || !text || *text) return 0;
    CoTaskMemFree(text);
    if (CALL(s, 5, name, (void *)0) || CALL(s, 4, &text) || text[0] != 'T' || text[2] != 'n' || text[3]) return 0;
    CoTaskMemFree(text);
    if (CALL(s, 6, &text) || *text) return 0; // the icon path is separate
    CoTaskMemFree(text);
    if (CALL(s, 8, &now) || now.a || now.d[0]) return 0;
    return !CALL(s, 9, &group, (void *)0) && !CALL(s, 8, &now) && now.a == 1 && now.d[0] == 4 &&
           CALL(s, 3, (U *)0) == 0x80004003u;
}
void mainCRTStartup(void) {
    static const Guid control = {0xf4b1a599, 0x7266, 0x4319, {0xa8, 0xca, 0xe7, 0x0a, 0xcb, 0x11, 0xe8, 0xcd}};
    static const Guid cls = {0xbcde0395, 0xe52f, 0x467c, {0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e}};
    static const Guid list = {0xa95664d2, 0x9614, 0x4f35, {0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6}};
    static const Guid client = {0x1cb9ad4c, 0xdbfa, 0x4c32, {0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2}};
    static const Guid render = {0xf294acfc, 0x3146, 0x4483, {0xa7, 0xbf, 0xad, 0xdc, 0xa7, 0xc2, 0x60, 0xe2}};
    char text[64];
    if (!fibers()) ExitProcess(1);
    if (sprintf(text, "%05d|%-4s|%x|%.2f", 42, "ab", 255u, 1.5) != 18 || strcmp(text, "00042|ab  |ff|1.50"))
        ExitProcess(2);
    Com *e = 0, *d = 0, *c = 0, *r = 0, *s = 0;
    CoInitializeEx(0, 0);
    if (CoCreateInstance(&cls, 0, 23, &list, (void **)&e)) ExitProcess(3);
    if (CALL(e, 4, (H)0, (H)0, &d)) ExitProcess(20);
    if (CALL(d, 3, &client, (H)23, (void *)0, &c)) ExitProcess(4);
    void *format = 0;
    if (CALL(c, 8, &format)) ExitProcess(5);
    const W *f = format;
    if (f[1] != 2 || *(const U *)(f + 2) != 48000 || f[7] != 32) ExitProcess(6);
    if (CALL(c, 3, (H)0, (H)0x40000, (int64_t)0, (int64_t)0, format, (void *)0)) ExitProcess(7);
    H event = CreateEventW(0, 0, 0, 0);
    U size = 0, sent = 0, late = 0;
    if (CALL(c, 13, event) || CALL(c, 4, &size) || !size || CALL(c, 14, &render, &r)) ExitProcess(8);
    if (CALL(c, 14, &control, &s) || session_state(s) != 0 || !session_texts(s)) ExitProcess(16);
    for (int started = 0; sent < 4 * 48000;) {
        U used = 0;
        float *out = 0;
        if (started && WaitForSingleObject(event, 2000)) ExitProcess(9);
        if (CALL(c, 6, &used) || used > size) ExitProcess(10);
        if (started && !used) ++late;
        U n = size - used;
        if (n) {
            if (CALL(r, 3, (H)n, &out)) ExitProcess(11);
            for (U i = 0; i < n; ++i) out[2 * i] = out[2 * i + 1] = sine(sent + i);
            if (CALL(r, 4, (H)n, (H)0)) ExitProcess(12);
            sent += n;
        }
        if (!started && CALL(c, 10)) ExitProcess(13);
        if (!started && session_state(s) != 1) ExitProcess(17);
        started = 1;
    }
    for (U used = 1; used; WaitForSingleObject(event, 20))
        if (CALL(c, 6, &used)) ExitProcess(14);
    if (CALL(c, 11)) ExitProcess(15);
    if (session_state(s) != 0) ExitProcess(18);
    CALL(s, 2);
    CoTaskMemFree(format);
    CALL(r, 2);
    CALL(c, 2);
    CALL(d, 2);
    CALL(e, 2);
    ExitProcess(late > 5 ? 100 + (late > 99 ? 99 : late) : 0);
}
