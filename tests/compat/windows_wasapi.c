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
#define CALL(o, slot, ...) (((U(*)(Com *, ...))(o)->v[slot])(o, ##__VA_ARGS__))
API __declspec(noreturn) void ExitProcess(U);
API H CreateEventW(void *, int, int, const W *);
API U WaitForSingleObject(H, U);
API U CoInitializeEx(void *, U);
API U CoCreateInstance(const Guid *, void *, U, const Guid *, void **);
API void CoTaskMemFree(void *);
API void *ConvertThreadToFiber(void *);
API void *CreateFiber(uint64_t, void (*)(void *), void *);
API void SwitchToFiber(void *);
API void DeleteFiber(void *);
API int ConvertFiberToThread(void);
API int IsThreadAFiber(void);
API int sprintf(char *, const char *, ...);
API int strcmp(const char *, const char *);

int _fltused;
static void *home;
static int turns;
static void other(void *data) {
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
void mainCRTStartup(void) {
    static const Guid cls = {0xbcde0395, 0xe52f, 0x467c, {0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e}};
    static const Guid list = {0xa95664d2, 0x9614, 0x4f35, {0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6}};
    static const Guid client = {0x1cb9ad4c, 0xdbfa, 0x4c32, {0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2}};
    static const Guid render = {0xf294acfc, 0x3146, 0x4483, {0xa7, 0xbf, 0xad, 0xdc, 0xa7, 0xc2, 0x60, 0xe2}};
    char text[64];
    if (!fibers()) ExitProcess(1);
    if (sprintf(text, "%05d|%-4s|%x|%.2f", 42, "ab", 255u, 1.5) != 18 || strcmp(text, "00042|ab  |ff|1.50"))
        ExitProcess(2);
    Com *e = 0, *d = 0, *c = 0, *r = 0;
    CoInitializeEx(0, 0);
    if (CoCreateInstance(&cls, 0, 23, &list, (void **)&e)) ExitProcess(3);
    if (CALL(e, 4, (uint64_t)0, (uint64_t)0, &d)) ExitProcess(20);
    if (CALL(d, 3, &client, (uint64_t)23, (void *)0, &c)) ExitProcess(4);
    void *format = 0;
    if (CALL(c, 8, &format)) ExitProcess(5);
    const W *f = format;
    if (f[1] != 2 || *(const U *)(f + 2) != 48000 || f[7] != 32) ExitProcess(6);
    if (CALL(c, 3, (uint64_t)0, (uint64_t)0x40000, (int64_t)0, (int64_t)0, format, (void *)0)) ExitProcess(7);
    H event = CreateEventW(0, 0, 0, 0);
    U size = 0, sent = 0, late = 0;
    if (CALL(c, 13, event) || CALL(c, 4, &size) || !size || CALL(c, 14, &render, &r)) ExitProcess(8);
    for (int started = 0; sent < 4 * 48000;) {
        U used = 0;
        float *out = 0;
        if (started && WaitForSingleObject(event, 2000)) ExitProcess(9);
        if (CALL(c, 6, &used) || used > size) ExitProcess(10);
        if (started && !used) ++late;
        U n = size - used;
        if (n) {
            if (CALL(r, 3, (uint64_t)n, &out)) ExitProcess(11);
            for (U i = 0; i < n; ++i) out[2 * i] = out[2 * i + 1] = sine(sent + i);
            if (CALL(r, 4, (uint64_t)n, (uint64_t)0)) ExitProcess(12);
            sent += n;
        }
        if (!started && CALL(c, 10)) ExitProcess(13);
        started = 1;
    }
    for (U used = 1; used; WaitForSingleObject(event, 20))
        if (CALL(c, 6, &used)) ExitProcess(14);
    if (CALL(c, 11)) ExitProcess(15);
    CoTaskMemFree(format);
    CALL(r, 2);
    CALL(c, 2);
    CALL(d, 2);
    CALL(e, 2);
    ExitProcess(late > 5 ? 100 + (late > 99 ? 99 : late) : 0);
}
