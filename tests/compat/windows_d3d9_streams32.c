// SPDX-License-Identifier: MIT
// Vertex streams of the PE32 Direct3D 9 provider: a stream the program does
// not use may come and go, and a stream it uses may be missing. A missing
// stream must never reach the graphics card. Exit 0 on success, the failing
// line otherwise.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport)
API __declspec(noreturn) void __stdcall ExitProcess(U);
API void __stdcall OutputDebugStringA(const char *);
API U __stdcall GetModuleHandleW(const W *);
API U __stdcall RegisterClassExW(const void *);
API U __stdcall DefWindowProcW(U, U, U, U);
API U __stdcall CreateWindowExW(U, const W *, const W *, U, int, int, int, int, U, U, U, void *);
API int __stdcall PeekMessageW(void *, U, U, U, U);
API U __stdcall DispatchMessageW(const void *);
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
} Position;
typedef struct {
    W stream, offset;
    unsigned char type, method, usage, index;
} Element;
typedef struct {
    int pitch;
    unsigned char *bits;
} Lock;
static void pump(void) {
    U msg[7];
    while (PeekMessageW(msg, 0, 0, 0, 1)) DispatchMessageW(msg);
}
static Object *device, *target, *copy;
static Object *filled(const void *data, U size) {
    Object *buffer = 0;
    unsigned char *to = 0;
    CHECK(!CALL(device, 26, U, U, U, U, Object **, U)(device, size, 8, 0, 1, &buffer, 0));
    CHECK(!CALL(buffer, 11, U, U, unsigned char **, U)(buffer, 0, 0, &to, 0) && to);
    for (U i = 0; i < size; ++i) to[i] = ((const unsigned char *)data)[i];
    CHECK(!CALL(buffer, 12)(buffer));
    return buffer;
}
static void stream(U slot, Object *buffer, U stride) {
    CHECK(!CALL(device, 100, U, Object *, U, U)(device, slot, buffer, 0, stride));
}
// Clear, draw one triangle over the upper left half, return a pixel in it.
static U draw(void) {
    Lock lock;
    CHECK(!CALL(device, 43, U, void *, U, U, float, U)(device, 0, 0, 1, 0xff204060, 1.0f, 0));
    CHECK(!CALL(device, 41)(device));
    CALL(device, 81, U, U, U)(device, 4, 0, 1);
    CHECK(!CALL(device, 42)(device));
    CHECK(!CALL(device, 32, Object *, Object *)(device, target, copy));
    CHECK(!CALL(copy, 13, Lock *, void *, U)(copy, &lock, 0, 0x10));
    U pixel = *(U *)(lock.bits + 50 * lock.pitch + 200) & 0xffffff;
    U beside = *(U *)(lock.bits + 440 * lock.pitch + 2400) & 0xffffff;
    CHECK(!CALL(copy, 14)(copy));
    CHECK(beside == 0x204060);
    return pixel;
}

void mainCRTStartup(void) {
    static const Position positions[3] = {{0, 0, 0.5f, 1}, {640, 0, 0.5f, 1}, {0, 480, 0.5f, 1}};
    static const U greens[3] = {0xff00ff00, 0xff00ff00, 0xff00ff00}, reds[3] = {0xffff0000, 0xffff0000, 0xffff0000};
    // Position in stream 0, colour in stream 2. Nothing uses stream 1.
    static const Element elements[3] = {{0, 0, 3, 0, 9, 0}, {2, 0, 4, 0, 10, 0}, {0xff, 0, 17, 0, 0, 0}};
    U instance = GetModuleHandleW(0);
    U class[12] = {48, 0, (U)DefWindowProcW, 0, 0, instance, 0, 0, 0, 0, (U)L"d3d9streams", 0};
    CHECK(RegisterClassExW(class));
    U window =
        CreateWindowExW(0, L"d3d9streams", L"Vertex streams", 0x90000000, 40, 40, 640, 480, 0, 0, instance, 0);
    CHECK(window);
    pump();
    Object *d3d = Direct3DCreate9(32), *declaration = 0;
    CHECK(d3d);
    U present[14] = {640, 480, 22, 1, 0, 0, 1, window, 1, 0, 0, 0, 0, 0x80000000};
    CHECK(!CALL(d3d, 16, U, U, U, U, void *, Object **)(d3d, 0, 1, window, 0x40, present, &device) && device);
    CHECK(!CALL(device, 38, U, Object **)(device, 0, &target));
    CHECK(!CALL(device, 36, U, U, U, U, Object **, U)(device, 640, 480, 22, 2, &copy, 0));
    CHECK(!CALL(device, 57, U, U)(device, 22, 1));  // no culling
    CHECK(!CALL(device, 57, U, U)(device, 137, 0)); // no lighting
    CHECK(!CALL(device, 86, const Element *, Object **)(device, elements, &declaration) && declaration);
    CHECK(!CALL(device, 87, Object *)(device, declaration));
    Object *place = filled(positions, sizeof positions), *green = filled(greens, sizeof greens),
           *red = filled(reds, sizeof reds);

    stream(0, place, sizeof(Position));
    stream(1, red, 4);
    stream(2, green, 4);
    CHECK(draw() == 0x00ff00);
    OutputDebugStringA("ALL STREAMS\n");
    // Only the set of streams changes, not a stride and not the declaration.
    stream(1, 0, 4);
    CHECK(draw() == 0x00ff00);
    OutputDebugStringA("UNUSED STREAM GONE\n");
    stream(1, red, 4);
    CHECK(draw() == 0x00ff00);
    OutputDebugStringA("UNUSED STREAM BACK\n");
    // The colour has no source. Its value is open, the program goes on.
    stream(2, 0, 4);
    U missing = draw();
    OutputDebugStringA("USED STREAM GONE ");
    number(missing);
    stream(1, 0, 4);
    draw();
    stream(0, 0, sizeof(Position));
    draw();
    OutputDebugStringA("NO STREAM\n");
    stream(0, place, sizeof(Position));
    stream(2, red, 4);
    CHECK(draw() == 0xff0000);
    OutputDebugStringA("STREAMS BACK\n");
    CHECK(!CALL(device, 17, void *, void *, U, void *)(device, 0, 0, 0, 0));
    pump();
    ExitProcess(0);
}
