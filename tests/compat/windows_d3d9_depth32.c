// SPDX-License-Identifier: MIT
// COM calls use the PE32 stdcall ABI. No access to private renderer fields.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct {
    void **vt;
} Object;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetModuleHandleW(const W *);
API W RegisterClassExW(const U *);
API U DefWindowProcW(U, U, U, U);
API U CreateWindowExW(U, const W *, const W *, U, int, int, int, int, U, U, U, U);
API int DestroyWindow(U);
API Object *Direct3DCreate9(U);
int _fltused;

#define CALL(o, n, ...) ((U(__stdcall *)(Object *, ##__VA_ARGS__))((o)->vt[n]))
#define DROP(o) CALL(o, 2)(o)
#define CHECK(c)                                                                                   \
    do {                                                                                           \
        if (!(c))                                                                                  \
            ExitProcess(__LINE__);                                                                 \
    } while (0)
#define STATE(i, v) CHECK(!CALL(d, 57, U, U)(d, i, v))
#define CLEAR(flags, z, stencil)                                                                   \
    CALL(d, 43, U, U, U, U, float, U)(d, 0, 0, flags, 0xff121212, z, stencil)
#define INVALID 0x8876086cu
#define UNAVAILABLE 0x8876086au
#define NOTFOUND 0x88760866u
static const U RED = 0xffff0000u, BLUE = 0xff0000ffu, GREEN = 0xff00ff00u;
static void paint(Object *d, float l, float r, U color) {
    struct {
        float x, y, z, rhw;
        U c;
    } v[3] = {{0, 0, l, 1, color}, {16, 0, r, 1, color}, {0, 16, l, 1, color}};
    CHECK(!CALL(d, 41)(d));
    CHECK(!CALL(d, 83, U, U, void *, U)(d, 4, 1, v, sizeof v[0]));
    CHECK(!CALL(d, 42)(d));
}
static U pixel(Object *d, U x) {
    Object *b = 0;
    struct {
        U pitch;
        U *p;
    } lock;
    CHECK(!CALL(d, 18, U, U, U, Object **)(d, 0, 0, 0, &b));
    CHECK(!CALL(b, 13, void *, U, U)(b, &lock, 0, 16));
    U color = lock.p[lock.pitch / 4 + x];
    CHECK(!CALL(b, 14)(b) && DROP(b) == 0);
    return color;
}
static void run(Object *f, U window, U fmt) {
    U pp[14] = {16, 16, 22, 1, 0, 0, 1, window, 1, 1, fmt, 1, 0, 0};
    U quality = 0;
    CHECK(!CALL(f, 10, U, U, U, U, U, U)(f, 0, 1, 22, 2, 1, fmt));
    CHECK(!CALL(f, 12, U, U, U, U, U)(f, 0, 1, 22, 21, fmt));
    CHECK(!CALL(f, 11, U, U, U, U, U, U *)(f, 0, 1, fmt, 1, 0, &quality) && quality == 1);
    CHECK(CALL(f, 10, U, U, U, U, U, U)(f, 0, 1, 22, 2, 3, fmt) == UNAVAILABLE);
    CHECK(CALL(f, 12, U, U, U, U, U)(f, 0, 1, 22, 12, fmt) == UNAVAILABLE);
    Object *d = 0, *s = 0, *other = 0;
    CHECK(!CALL(f, 16, U, U, U, U, U *, Object **)(f, 0, 1, window, 32, pp, &d));
    U caps[76], desc[8], value;
    CHECK(!CALL(d, 7, U *)(d, caps) && caps[10] == 255 && caps[34] == 255);
    CHECK(!CALL(d, 40, Object **)(d, &s) && s);
    CHECK(!CALL(s, 12, U *)(s, desc) && desc[0] == fmt && desc[2] == 2 && desc[7] == 16);
    CHECK(CALL(s, 13, void *, U, U)(s, desc, 0, 16) == INVALID);
    CHECK(CALL(d, 16, U *)(d, pp) == INVALID);
    CHECK(!CALL(d, 39, Object *)(d, 0));
    CHECK(CALL(d, 40, Object **)(d, &other) == NOTFOUND && !other && CLEAR(2, 1.f, 0) == INVALID);
    CHECK(!CALL(d, 39, Object *)(d, s));
    CHECK(!DROP(s));
    CHECK(!CALL(d, 58, U, U *)(d, 7, &value) && value == 1);
    CHECK(!CALL(d, 58, U, U *)(d, 23, &value) && value == 4);
    CHECK(!CALL(d, 89, U)(d, 0x44));
    CHECK(!CLEAR(3, 1.f, 0));
    paint(d, .25f, .25f, RED);
    paint(d, .75f, .75f, BLUE);
    CHECK(pixel(d, 2) == RED);
    CHECK(CLEAR(3, 1.1f, 0) == INVALID && pixel(d, 2) == RED);
    int area[4] = {0, 0, 4, 4};
    CHECK(!CALL(d, 43, U, void *, U, U, float, U)(d, 1, area, 2, 0, 1.f, 0));
    paint(d, .5f, .5f, GREEN);
    CHECK(pixel(d, 2) == GREEN && pixel(d, 8) == RED);
    CHECK(!CLEAR(2, .5f, 0));
    paint(d, .25f, .75f, BLUE);
    CHECK(pixel(d, 2) == BLUE && pixel(d, 12) == RED);
    CHECK(!CLEAR(2, .5f, 0));
    paint(d, .500001f, .500001f, GREEN);
    CHECK(pixel(d, 2) == (fmt == 80 ? GREEN : BLUE));
    STATE(23, 5);
    STATE(14, 0);
    paint(d, .9f, .9f, RED);
    paint(d, .8f, .8f, BLUE);
    CHECK(pixel(d, 2) == BLUE);
    STATE(7, 0);
    paint(d, .1f, .1f, GREEN);
    CHECK(pixel(d, 2) == GREEN);
    STATE(14, 1);
    STATE(7, 1);
    STATE(23, 4);
    if (fmt == 75) {
        CHECK(!CLEAR(7, .5f, 0x12));
        STATE(52, 1);
        STATE(56, 3);
        STATE(57, 0x12);
        STATE(54, 4);
        paint(d, .9f, .9f, RED);
        CHECK(pixel(d, 2) == 0xff121212);
        CHECK(!CLEAR(2, 1.f, 0));
        paint(d, .3f, .3f, RED);
        CHECK(pixel(d, 2) == 0xff121212);
        STATE(57, 0x13);
        paint(d, .3f, .3f, BLUE);
        CHECK(pixel(d, 2) == BLUE);
        CHECK(!CLEAR(4, 0.f, 0x13));
        paint(d, .6f, .6f, RED);
        CHECK(pixel(d, 2) == BLUE);
    } else
        CHECK(CLEAR(5, 1.f, 0) == INVALID && pixel(d, 2) == GREEN);
    pp[10] = 79;
    CHECK(CALL(d, 16, U *)(d, pp) == UNAVAILABLE);
    CHECK(!CALL(d, 40, Object **)(d, &s) && !CALL(s, 12, U *)(s, desc) && desc[0] == fmt);
    CHECK(!DROP(s));
    pp[9] = 0;
    CHECK(!CALL(d, 16, U *)(d, pp));
    CHECK(CLEAR(2, 1.f, 0) == INVALID && CALL(d, 40, Object **)(d, &s) == NOTFOUND && !s);
    CHECK(!CALL(d, 58, U, U *)(d, 7, &value) && !value);
    pp[9] = 1;
    pp[10] = fmt;
    CHECK(!CALL(d, 16, U *)(d, pp) && !CALL(d, 40, Object **)(d, &s));
    CHECK(DROP(d) == 1 && !CALL(s, 3, Object **)(s, &other) && other == d);
    CHECK(DROP(other) == 1 && DROP(s) == 0);
}
static U __stdcall proc(U hwnd, U msg, U w, U l) {
    return msg == 0x81 ? 1 : DefWindowProcW(hwnd, msg, w, l);
}
void mainCRTStartup(void) {
    static const W name[] = L"WXE32Depth";
    U module = GetModuleHandleW(0);
    U wc[12] = {sizeof wc, 0, (U)proc, [5] = module, [10] = (U)name};
    if (!module || !RegisterClassExW(wc))
        ExitProcess(1);
    U window =
        CreateWindowExW(0, name, L"D3D9 depth PE32", 0x90000000, 60, 60, 320, 240, 0, 0, module, 0);
    if (!window)
        ExitProcess(2);
    Object *f = Direct3DCreate9(32);
    CHECK(f);
    run(f, window, 80);
    run(f, window, 77);
    run(f, window, 75);
    U pp[14] = {16, 16, 22, 1, 0, 0, 1, window, 1, 0, 0, 1, 0, 0};
    Object *d = 0, *z = 0;
    CHECK(!CALL(f, 16, U, U, U, U, U *, Object **)(f, 0, 1, window, 36, pp, &d));
    CHECK(!CALL(d, 29, U,U,U,U,U,U,Object **,U)(d, 32, 16, 75, 0, 0, 1, &z, 0));
    CHECK(!CALL(d, 39, Object *)(d, z) && !DROP(z));
    CHECK(!CALL(d, 89, U)(d, 0x44));
    STATE(7, 1);
    CHECK(!CLEAR(7, 1.f, 0));
    paint(d, .25f, .25f, RED);
    paint(d, .75f, .75f, BLUE);
    CHECK(pixel(d, 1) == RED);
    CHECK(!CALL(d, 40, Object **)(d, &z));
    CHECK(CALL(d, 16, U *)(d, pp) == INVALID);
    CHECK(!DROP(z) && !CALL(d, 16, U *)(d, pp) && !DROP(d));
    CHECK(!DROP(f));
    CHECK(DestroyWindow(window));
    ExitProcess(0);
}
