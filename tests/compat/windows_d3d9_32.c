// SPDX-License-Identifier: MIT
// PE32 Direct3D9. Check actual back-buffer and window pixels independently.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct {
    void **vt;
} Object;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetModuleHandleW(const W *);
API U LoadLibraryA(const char *);
API void *GetProcAddress(U, const char *);
API W RegisterClassExW(const U *);
API U DefWindowProcW(U, U, U, U);
API U CreateWindowExW(U, const W *, const W *, U, int, int, int, int, U, U, U, U);
API int DestroyWindow(U);
API U GetDC(U);
API int ReleaseDC(U, U);
API U GetPixel(U, int, int);
API Object *Direct3DCreate9(U);
int _fltused;

// Use a fixed-width stdcall prototype for every slot.
#define METHOD(o, n, ...) ((U(__stdcall *)(Object *, ##__VA_ARGS__))((o)->vt[n]))
#define DROP(o) METHOD(o, 2)(o)
#define INVALID 0x8876086cu
#define UNAVAILABLE 0x8876086au
static U __stdcall proc(U hwnd, U msg, U w, U l) {
    return msg == 0x81 ? 1 : DefWindowProcW(hwnd, msg, w, l);
}
void mainCRTStartup(void) {
    static const W name[] = L"WXE32D3D";
    U module = GetModuleHandleW(0);
    U wc[12] = {sizeof wc, 0, (U)proc, [5] = module, [10] = (U)name};
    if (!module || !RegisterClassExW(wc))
        ExitProcess(1);
    U window =
        CreateWindowExW(0, name, L"D3D9 PE32", 0x90000000, 60, 60, 320, 240, 0, 0, module, 0);
    if (!window)
        ExitProcess(2);
    U dll = LoadLibraryA("d3d9.dll");
    Object *(__stdcall * factory)(U) = GetProcAddress(dll, "Direct3DCreate9");
    if (!dll || !factory || factory(0))
        ExitProcess(3);
    Object *f = Direct3DCreate9(32), *d = 0, *s = 0, *other = 0;
    if (!f || METHOD(f, 4)(f) != 1 || METHOD(f, 6, U, U)(f, 0, 22) < 1)
        ExitProcess(4);
    U id[276], mode[4], caps[77], quality = 0;
    caps[76] = id[275] = 1234;
    if (METHOD(f, 5, U, U, U *)(f, 0, 0, id) || !id[128] || id[275] != 1234 ||
        METHOD(f, 7, U, U, U, U *)(f, 0, 22, 0, mode) || !mode[0] || !mode[1] || mode[3] != 22 ||
        METHOD(f, 8, U, U *)(f, 1, mode) != INVALID || !METHOD(f, 15, U)(f, 0))
        ExitProcess(5);
    if (METHOD(f, 14, U, U, U *)(f, 0, 1, caps) || caps[0] != 1 || !caps[45] || caps[49] ||
        caps[51] || caps[76] != 1234 || (caps[7] & 0x10000) ||
        METHOD(f, 9, U, U, U, U, U)(f, 0, 1, 22, 22, 1) ||
        METHOD(f, 10, U, U, U, U, U, U)(f, 0, 1, 22, 1, 1, 22) ||
        METHOD(f, 11, U, U, U, U, U, U *)(f, 0, 1, 22, 1, 0, &quality) || quality != 1 ||
        METHOD(f, 12, U, U, U, U, U)(f, 0, 1, 22, 22, 79) != UNAVAILABLE)
        ExitProcess(6);
    U pp[14] = {[6] = 1, [8] = 1, [11] = 1};
    if (METHOD(f, 16, U, U, U, U, U *, Object **)(f, 0, 1, window, 64, pp, &d) != UNAVAILABLE ||
        d || METHOD(f, 16, U, U, U, U, U *, Object **)(f, 0, 1, window, 36, pp, &d) || !d ||
        pp[0] != 320 || pp[1] != 240 || pp[2] != 22 || pp[3] != 1)
        ExitProcess(7);
    if (METHOD(d, 6, Object **)(d, &other) || other != f || DROP(other) != 2 || DROP(f) != 1)
        ExitProcess(8);
    if (METHOD(d, 23, U, U, U, U, U, U, Object **, U)(d, 1, 1, 1, 0, 111, 1, &other, 0) !=
            UNAVAILABLE ||
        METHOD(d, 89, U)(d, 0x44) || METHOD(d, 57, U, U)(d, 22, 1) ||
        METHOD(d, 43, U, U, U, U, float, U)(d, 0, 0, 1, 0xff123456, 1.f, 0))
        ExitProcess(9);
    static const struct {
        float x, y, z, rhw;
        U color;
    } tri[] = {{40, 40, .5f, 1, 0xff32da64},
               {280, 40, .5f, 1, 0xff32da64},
               {160, 210, .5f, 1, 0xff32da64}};
    if (METHOD(d, 41)(d) || METHOD(d, 41)(d) != INVALID ||
        METHOD(d, 83, U, U, const void *, U)(d, 4, 1, tri, sizeof tri[0]) || METHOD(d, 42)(d) ||
        METHOD(d, 42)(d) != INVALID)
        ExitProcess(10);
    U desc[8];
    struct {
        U pitch;
        U *pixels;
    } lock;
    if (METHOD(d, 18, U, U, U, Object **)(d, 0, 0, 0, &s) || !s ||
        METHOD(d, 38, U, Object **)(d, 0, &other) || other != s || DROP(other) != 1 ||
        METHOD(d, 16, U *)(d, pp) != INVALID || METHOD(s, 12, U *)(s, desc) || desc[6] != 320 ||
        desc[7] != 240 || METHOD(s, 13, void *, U, U)(s, &lock, 0, 16) || lock.pitch != 1280 ||
        lock.pixels[120 * 320 + 160] != 0xff32da64 || lock.pixels[0] != 0xff123456)
        ExitProcess(11);
    if (METHOD(d, 17, U, U, U, U)(d, 0, 0, 0, 0) != INVALID || METHOD(s, 14)(s) ||
        METHOD(d, 17, U, U, U, U)(d, 0, 0, 0, 0))
        ExitProcess(12);
    U dc = GetDC(window);
    if (!dc || GetPixel(dc, 160, 120) != 0x64da32 || GetPixel(dc, 0, 0) != 0x563412 ||
        !ReleaseDC(window, dc))
        ExitProcess(13);
    U full[14] = {800, 600, 22, 1, [6] = 1, [12] = 75, [13] = 1};
    U count = METHOD(f, 6, U, U)(f, 0, 22), found = 0;
    for (U i = 0; i < count; ++i) {
        if (METHOD(f, 7, U, U, U, U *)(f, 0, 22, i, mode)) ExitProcess(15);
        found += mode[0] == 800 && mode[1] == 600;
    }
    if (found != 1 || METHOD(f, 7, U, U, U, U *)(f, 0, 22, count, mode) != INVALID ||
        DROP(s) || METHOD(d, 16, U *)(d, full) ||
        METHOD(d, 43, U, U, U, U, float, U)(d, 0, 0, 1, 0xff123456, 1.f, 0) ||
        METHOD(d, 17, U, U, U, U)(d, 0, 0, 0, 0)) ExitProcess(16);
    dc = GetDC(window);
    if (!dc || GetPixel(dc, 0, 0) != 0x563412 || !ReleaseDC(window, dc)) ExitProcess(17);
    full[0] = 799;
    pp[0] = pp[1] = 0;
    if (METHOD(d, 16, U *)(d, full) != INVALID) ExitProcess(18);
    if (METHOD(d, 16, U *)(d, pp) || pp[0] != 320 || pp[1] != 240 || METHOD(d, 18, U, U, U, Object **)(d, 0, 0, 0, &s) ||
        DROP(d) != 1 || METHOD(s, 3, Object **)(s, &other) || other != d || DROP(other) != 1 ||
        DROP(s) || !DestroyWindow(window))
        ExitProcess(14);
    ExitProcess(0);
}
