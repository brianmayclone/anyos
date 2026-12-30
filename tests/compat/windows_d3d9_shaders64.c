// SPDX-License-Identifier: MIT
// A 64-bit Direct3D 9 program that needs a graphics card with shaders. It
// asks for the abilities a game looks at, draws with shaders of version 3 and
// reads the picture back. Exit 0 on success, otherwise the failing line.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
#define API __declspec(dllimport)
API __declspec(noreturn) void ExitProcess(U);
API H GetModuleHandleW(const uint16_t *);
API uint16_t RegisterClassExW(const void *);
API H DefWindowProcW(H, U, H, H);
API H CreateWindowExW(U, const uint16_t *, const uint16_t *, U, int, int, int, int, H, H, H, void *);
typedef struct Object {
    void **vt;
} Object;
API Object *Direct3DCreate9(U);
#define CALL(o, slot, ...) ((U(*)(Object *, ##__VA_ARGS__))(o)->vt[slot])
#define CHECK(c) do { if (!(c)) ExitProcess(__LINE__); } while (0)
enum { RELEASE = 2, SIDE = 64, X8R8G8B8 = 22, A8R8G8B8 = 21, D24S8 = 75, HAL = 1, SURFACE = 1, TEXTURE = 3 };
typedef struct {
    U size, style;
    H (*proc)(H, U, H, H);
    int class_extra, window_extra;
    H instance, icon, cursor, brush;
    const uint16_t *menu, *name;
    H small;
} Class;
typedef struct {
    U width, height, format, count, samples, quality, swap;
    H window;
    U windowed, depth, depth_format, flags, hz, interval;
} Present;

int _fltused;
void *memset(void *p, int c, size_t n) {
    for (unsigned char *d = p; n; --n) *d++ = (unsigned char)c;
    return p;
}
static const U vertex[] = {
    0xfffe0300,                         // vs_3_0
    0x0200001f, 0x80000000, 0x900f0000, // dcl_position v0
    0x0200001f, 0x80000000, 0xe00f0000, // dcl_position o0
    0x02000001, 0xe00f0000, 0x90e40000, // mov o0, v0
    0x0000ffff,
};
static const U pixel[] = {
    0xffff0300,                         // ps_3_0
    0x02000001, 0x800f0800, 0xa0e40000, // mov oC0, c0
    0x0000ffff,
};
static const float corners[3][4] = {{-1, 1, 0.5f, 1}, {3, 1, 0.5f, 1}, {-1, -3, 0.5f, 1}};
static const float green[4] = {0, 1, 0, 1};

void mainCRTStartup(void) {
    H instance = GetModuleHandleW(0);
    Class class = {.size = sizeof class, .proc = DefWindowProcW, .instance = instance, .name = L"d3d9shaders"};
    CHECK(RegisterClassExW(&class));
    H window = CreateWindowExW(0, class.name, class.name, 0x90000000, 40, 40, 200, 200, 0, 0, instance, 0);
    CHECK(window);
    Object *d3d = Direct3DCreate9(32), *device = 0, *vs = 0, *ps = 0, *target = 0, *copy = 0;
    CHECK(d3d && CALL(d3d, 4)(d3d));
    U caps[128] = {0};
    CHECK(!CALL(d3d, 14, U, U, void *)(d3d, 0, HAL, caps));
    CHECK(caps[49] >= 0xfffe0300 && caps[51] >= 0xffff0300);
    CHECK(CALL(d3d, 6, U, U)(d3d, 0, X8R8G8B8));
    for (U windowed = 0; windowed < 2; ++windowed)
        CHECK(!CALL(d3d, 9, U, U, U, U, U)(d3d, 0, HAL, X8R8G8B8, A8R8G8B8, windowed));
    CHECK(!CALL(d3d, 10, U, U, U, U, U, U)(d3d, 0, HAL, X8R8G8B8, 2, SURFACE, D24S8));
    CHECK(!CALL(d3d, 10, U, U, U, U, U, U)(d3d, 0, HAL, X8R8G8B8, 0, TEXTURE, 0x35545844)); // DXT5
    CHECK(!CALL(d3d, 12, U, U, U, U, U)(d3d, 0, HAL, X8R8G8B8, A8R8G8B8, D24S8));
    Present present = {SIDE, SIDE, X8R8G8B8, 1, 0, 0, 1, window, 1, 1, D24S8, 0, 0, 0x80000000};
    CHECK(!CALL(d3d, 16, U, U, H, U, void *, Object **)(d3d, 0, HAL, window, 0x40, &present, &device));
    CHECK(!CALL(device, 38, U, Object **)(device, 0, &target));
    CHECK(!CALL(device, 36, U, U, U, U, Object **, void *)(device, SIDE, SIDE, X8R8G8B8, 2, &copy, 0));
    CHECK(!CALL(device, 91, const U *, Object **)(device, vertex, &vs));
    CHECK(!CALL(device, 106, const U *, Object **)(device, pixel, &ps));
    CHECK(!CALL(device, 57, U, U)(device, 22, 1)); // no culling
    CHECK(!CALL(device, 89, U)(device, 0x4002));   // position with four numbers
    CHECK(!CALL(device, 92, Object *)(device, vs) && !CALL(device, 107, Object *)(device, ps));
    CHECK(!CALL(device, 109, U, const float *, U)(device, 0, green, 1));
    CHECK(!CALL(device, 43, U, void *, U, U, float, U)(device, 0, 0, 3, 0xffff0000, 1.0f, 0));
    CHECK(!CALL(device, 41)(device));
    CHECK(!CALL(device, 83, U, U, const void *, U)(device, 4, 1, corners, sizeof corners[0]));
    CHECK(!CALL(device, 42)(device));
    CHECK(!CALL(device, 32, Object *, Object *)(device, target, copy));
    struct { int pitch; unsigned char *bits; } lock;
    CHECK(!CALL(copy, 13, void *, void *, U)(copy, &lock, 0, 0x10));
    CHECK((*(U *)(lock.bits + SIDE / 2 * lock.pitch + SIDE / 2 * 4) & 0xffffff) == 0x00ff00);
    CHECK(!CALL(copy, 14)(copy));
    CHECK(!CALL(device, 17, void *, void *, H, void *)(device, 0, 0, 0, 0));
    ExitProcess(0);
}
