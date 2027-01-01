// SPDX-License-Identifier: MIT
// Hardware Direct3D 9 through the PE32 provider in the image. Draws
// from a vertex buffer, reads the target back, presents to a window and
// reports the frame rate. Exit 0 on success, the failing line otherwise.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport)
API __declspec(noreturn) void __stdcall ExitProcess(U);
API void __stdcall OutputDebugStringA(const char *);
API U __stdcall GetTickCount(void);
API U __stdcall GetModuleHandleW(const W *);
API U __stdcall RegisterClassExW(const void *);
API U __stdcall DefWindowProcW(U, U, U, U);
API U __stdcall CreateWindowExW(U, const W *, const W *, U, int, int, int, int, U, U, U, void *);
API int __stdcall PeekMessageW(void *, U, U, U, U);
API U __stdcall DispatchMessageW(const void *);
API U __stdcall GetDC(U);
API int __stdcall ReleaseDC(U, U);
API U __stdcall GetPixel(U, int, int);
API U __stdcall SetPixel(U, int, int, U);
API int __stdcall TextOutW(U, int, int, const W *, int);
API U __stdcall SetTextColor(U, U);
API int __stdcall SetBkMode(U, int);
typedef struct Object {
    void **vt;
} Object;
API Object *__stdcall Direct3DCreate9(U);
#define CALL(o, slot, ...) ((U(__stdcall *)(Object *, ##__VA_ARGS__))(o)->vt[slot])
#define CHECK(c)                   \
    do {                           \
        if (!(c)) {                \
            number(__LINE__);      \
            ExitProcess(__LINE__); \
        }                          \
    } while (0)

int _fltused;
void *memset(void *p, int c, unsigned n) {
    for (unsigned char *d = p; n; --n) *d++ = (unsigned char)c;
    return p;
}
static void number(U value) {
    char text[14];
    unsigned at = sizeof text;
    text[--at] = 0;
    text[--at] = '\n';
    do text[--at] = (char)('0' + value % 10);
    while (value /= 10);
    OutputDebugStringA(text + at);
}
typedef struct {
    float x, y, z, w;
    U color;
} Vertex;
typedef struct {
    int pitch;
    unsigned char *bits;
} Lock;
static void pump(void) {
    U msg[7];
    while (PeekMessageW(msg, 0, 0, 0, 1)) DispatchMessageW(msg);
}
static char identifier[1100];

// GDI draws on an offscreen surface: IDirect3DSurface9::GetDC and ReleaseDC.
static void gdi_surface(Object *device, U format, U expected) {
    Object *surface = 0;
    Lock lock;
    U dc = 0, other = 0, text = 0, size = format == 23 ? 2 : 4;
    CHECK(!CALL(device, 36, U, U, U, U, Object **, U)(device, 200, 60, format, 2, &surface, 0));
    CHECK(!CALL(surface, 13, Lock *, void *, U)(surface, &lock, 0, 0));
    for (U y = 0; y < 60; ++y) memset(lock.bits + (int)y * lock.pitch, 0, 200 * size);
    if (size == 4) lock.bits[3] = 0x80;
    CHECK(CALL(surface, 15, U *)(surface, &dc)); // locked
    CHECK(!CALL(surface, 14)(surface));
    CHECK(!CALL(surface, 15, U *)(surface, &dc) && dc);
    CHECK(CALL(surface, 15, U *)(surface, &other));
    CHECK(CALL(surface, 13, Lock *, void *, U)(surface, &lock, 0, 0));
    CHECK(GetPixel(dc, 5, 5) == 0);
    SetPixel(dc, 3, 2, 0x0000ff); // red
    SetTextColor(dc, 0xffffff);
    SetBkMode(dc, 1);
    CHECK(TextOutW(dc, 20, 20, L"Surface", 7));
    CHECK(CALL(surface, 16, U)(surface, dc + 4));
    CHECK(!CALL(surface, 16, U)(surface, dc));
    CHECK(CALL(surface, 16, U)(surface, dc));
    CHECK(!CALL(surface, 13, Lock *, void *, U)(surface, &lock, 0, 0x10));
    const unsigned char *red = lock.bits + 2 * lock.pitch + 3 * size;
    CHECK((size == 2 ? (U) * (const W *)red : *(const U *)red) == expected);
    if (size == 4) CHECK(*(U *)lock.bits == 0x80000000); // untouched pixels keep their alpha
    for (U y = 15; y < 50; ++y)
        for (U x = 0; x < 150 * size; ++x) text += lock.bits[(int)y * lock.pitch + x] != 0;
    CHECK(text > 40);
    CHECK(!CALL(surface, 14)(surface));
    CALL(surface, 2)(surface);
}

void mainCRTStartup(void) {
    U instance = GetModuleHandleW(0);
    U class[12] = {48, 0, (U)DefWindowProcW, 0, 0, instance, 0, 0, 0, 0, (U)L"d3d9provider", 0};
    CHECK(RegisterClassExW(class));
    U window = CreateWindowExW(0, L"d3d9provider", L"Direct3D 9 provider", 0x90000000, 40, 40, 640, 480, 0, 0,
                               instance, 0);
    CHECK(window);
    pump();
    Object *d3d = Direct3DCreate9(32), *device = 0;
    CHECK(d3d);
    CHECK(!CALL(d3d, 5, U, U, void *)(d3d, 0, 0, identifier));
    // The VirGL provider identifies its virtual adapter as a GTX 970.
    U version[4];
    __builtin_memcpy(version, identifier + 1056, sizeof version);
    CHECK(version[2] == 0x10de && version[3] == 0x13c2);
    CHECK(version[1] == (9 << 16 | 18) && version[0] == (13 << 16 | 4052));
    OutputDebugStringA("ADAPTER ");
    OutputDebugStringA(identifier + 512);
    OutputDebugStringA("\n");
    // 640x480 X8R8G8B8, discard, windowed, D24S8, no vertical sync.
    U present[14] = {640, 480, 22, 1, 0, 0, 1, window, 1, 1, 75, 0, 0, 0x80000000};
    CHECK(!CALL(d3d, 16, U, U, U, U, void *, Object **)(d3d, 0, 1, window, 0x40, present, &device) && device);

    Object *buffer = 0, *target = 0, *copy = 0;
    CHECK(!CALL(device, 26, U, U, U, U, Object **, U)(device, 3 * sizeof(Vertex), 8, 0x44, 1, &buffer, 0));
    Vertex *v = 0;
    CHECK(!CALL(buffer, 11, U, U, Vertex **, U)(buffer, 0, 0, &v, 0) && v);
    v[0] = (Vertex){0, 0, 0.5f, 1, 0xff00ff00};
    v[1] = (Vertex){640, 0, 0.5f, 1, 0xff00ff00};
    v[2] = (Vertex){0, 480, 0.5f, 1, 0xff00ff00};
    CHECK(!CALL(buffer, 12)(buffer));
    CHECK(!CALL(device, 57, U, U)(device, 22, 1));  // no culling
    CHECK(!CALL(device, 57, U, U)(device, 137, 0)); // no lighting
    CHECK(!CALL(device, 89, U)(device, 0x44));      // XYZRHW | DIFFUSE

    gdi_surface(device, 22, 0xff0000);
    gdi_surface(device, 21, 0xff0000);
    gdi_surface(device, 23, 0xf800);
    OutputDebugStringA("GDI\n");

    U start = 0, frames = 0, elapsed = 0;
    for (U i = 0; elapsed < 5000; ++i) {
        CHECK(!CALL(device, 43, U, void *, U, U, float, U)(device, 0, 0, 3, 0xff204060, 1.0f, 0));
        CHECK(!CALL(device, 41)(device));
        CHECK(!CALL(device, 100, U, Object *, U, U)(device, 0, buffer, 0, sizeof(Vertex)));
        CHECK(!CALL(device, 81, U, U, U)(device, 4, 0, 1));
        CHECK(!CALL(device, 42)(device));
        if (!i) {
            Lock lock;
            CHECK(!CALL(device, 38, U, Object **)(device, 0, &target));
            CHECK(!CALL(device, 36, U, U, U, U, Object **, U)(device, 640, 480, 22, 2, &copy, 0));
            CHECK(!CALL(device, 32, Object *, Object *)(device, target, copy));
            CHECK(!CALL(copy, 13, Lock *, void *, U)(copy, &lock, 0, 0x10));
            CHECK((*(U *)(lock.bits + 50 * lock.pitch + 200) & 0xffffff) == 0x00ff00);
            CHECK((*(U *)(lock.bits + 440 * lock.pitch + 2400) & 0xffffff) == 0x204060);
            CHECK(!CALL(copy, 14)(copy));
            OutputDebugStringA("RENDERED\n");
        }
        CHECK(!CALL(device, 17, void *, void *, U, void *)(device, 0, 0, 0, 0));
        pump();
        // Skip pipeline creation in the measurement.
        if (i == 30) start = GetTickCount();
        if (i > 30) {
            frames++;
            elapsed = GetTickCount() - start;
        }
    }
    OutputDebugStringA("FRAMES/10S ");
    number(frames * 10000 / elapsed);
    U dc = GetDC(window);
    U inside = GetPixel(dc, 50, 50), outside = GetPixel(dc, 600, 440);
    ReleaseDC(window, dc);
    OutputDebugStringA("PIXELS ");
    number(inside);
    number(outside);
    CALL(copy, 2)(copy);
    CALL(target, 2)(target);
    CALL(buffer, 2)(buffer);
    CHECK(!CALL(device, 2)(device));
    CHECK(!CALL(d3d, 2)(d3d));
    ExitProcess(0);
}
