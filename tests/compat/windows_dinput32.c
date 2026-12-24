// SPDX-License-Identifier: MIT
// PE32 DirectInput 8. windows_dinput32.py injects the matching events after
// each READY line. Expect exit 0.
#include <stdint.h>
typedef uint32_t U;
typedef int32_t I;
typedef struct { void **vt; } Object;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API void OutputDebugStringA(const char *);
API U CreateEventA(void *, int, int, const char *);
API U WaitForSingleObject(U, U);
API void Sleep(U);
API U GetTickCount(void);
API U GetModuleHandleA(const char *);
API U RegisterClassA(const void *);
API U CreateWindowExA(U, const char *, const char *, U, I, I, I, I, U, U, U, void *);
API int ShowWindow(U, int);
API int SetForegroundWindow(U);
API U DefWindowProcA(U, U, U, U);
API int PeekMessageA(void *, U, U, U, U);
API U DispatchMessageA(const void *);
API U DirectInput8Create(U, U, const U *, Object **, void *);
#define M(o, n, ...) ((U(__stdcall *)(Object *, ##__VA_ARGS__))((o)->vt[n]))
#define NEED(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define OK(x) NEED((x) == 0)
#define BAD 0x80070057u
#define NOT_ACQUIRED 0x8007000cu
void *memset(void *p, int v, unsigned n) { for (char *c = p; n--;) *c++ = (char)v; return p; }
void *memcpy(void *p, const void *q, unsigned n) { const char *s = q; for (char *c = p; n--;) *c++ = *s++; return p; }

static const U ansi[] = {0xbf798030, 0x4da2483a, 0x645d99aa, 0x009736ed};
static const U wide[] = {0xbf798031, 0x4da2483a, 0x645d99aa, 0x009736ed};
static const U mouse_id[] = {0x6f1d2b60, 0x11cfd5a0, 0x4544c7bf, 0x00005453};
static const U keyboard_id[] = {0x6f1d2b61, 0x11cfd5a0, 0x4544c7bf, 0x00005453};
static const U key_id[] = {0x55728220, 0x11cfd33c, 0x4544c7bf, 0x00005453};
static const U axis_id[3][4] = {{0xa36d02e0, 0x11cfc9f3, 0x4544c7bf, 0x00005453},
                                {0xa36d02e1, 0x11cfc9f3, 0x4544c7bf, 0x00005453},
                                {0xa36d02e2, 0x11cfc9f3, 0x4544c7bf, 0x00005453}};
typedef struct { const U *guid; U offset, type, flags; } Item;
typedef struct { U size, item, flags, bytes, count; const Item *items; } Format;
typedef struct { U offset, data, time, sequence, app; } Event;
static Item keys[256], pointer[7];
static U found;
static int __stdcall each(const U *instance, void *context) {
    NEED(context == &found && instance[0] == 580 && ((const char *)instance)[40]);
    ++found;
    return 1;
}
static int __stdcall object(const U *item, void *context) {
    NEED(item[0] == 316 && ((const char *)item)[32]);
    ++*(U *)context;
    return 1;
}
static void pump(void) {
    U message[7];
    while (PeekMessageA(message, 0, 0, 0, 1)) DispatchMessageA(message);
}
void mainCRTStartup(void) {
    U module = GetModuleHandleA(0);
    Object *di = 0, *keyboard = 0, *mouse = 0;
    NEED(DirectInput8Create(module, 0x700, ansi, &di, 0) == 0x80070481);
    OK(DirectInput8Create(module, 0x800, wide, &di, 0));
    NEED(M(di, 2)(di) == 0);
    OK(DirectInput8Create(module, 0x800, ansi, &di, 0));
    OK(M(di, 4, U, void *, void *, U)(di, 0, each, &found, 1));
    NEED(found == 2);
    OK(M(di, 4, U, void *, void *, U)(di, 4, each, &found, 1)); // game controllers
    NEED(found == 2);
    NEED(M(di, 3, const U *, Object **, void *)(di, key_id, &mouse, 0) == 0x80040154);
    OK(M(di, 3, const U *, Object **, void *)(di, keyboard_id, &keyboard, 0));
    OK(M(di, 3, const U *, Object **, void *)(di, mouse_id, &mouse, 0));

    U class[10] = {0, (U)DefWindowProcA, 0, 0, module, 0, 0, 0, 0, (U) "WxeInput"};
    NEED(RegisterClassA(class));
    U window = CreateWindowExA(0, "WxeInput", "DirectInput", 0x10cf0000, 200, 150, 500, 400, 0, 0, module, 0);
    NEED(window);
    ShowWindow(window, 5);
    SetForegroundWindow(window);
    for (U i = 0; i < 20; ++i) pump(), Sleep(20);

    U caps[11] = {44}, count = 0;
    OK(M(mouse, 3, U *)(mouse, caps));
    NEED(caps[3] == 3 && caps[4] == 5);
    OK(M(mouse, 4, void *, void *, U)(mouse, object, &count, 3)); // DIDFT_AXIS
    NEED(count == 3);
    count = 0;
    OK(M(keyboard, 4, void *, void *, U)(keyboard, object, &count, 0));
    NEED(count > 100);

    // The layouts of c_dfDIKeyboard and c_dfDIMouse.
    for (U i = 0; i < 256; ++i) keys[i] = (Item){key_id, i, 0x8000000c | i << 8, 0};
    for (U i = 0; i < 7; ++i)
        pointer[i] = (Item){i < 3 ? axis_id[i] : 0, i < 3 ? i * 4 : 9 + i, (i < 3 ? 0xffff03 : 0xffff0c) | (i == 2 || i > 4 ? 0x80000000 : 0), 0};
    Format kf = {24, 16, 2, 256, 256, keys}, mf = {24, 16, 2, 16, 7, pointer};
    unsigned char state[256];
    NEED(M(keyboard, 7)(keyboard) == BAD); // no data format
    OK(M(keyboard, 11, Format *)(keyboard, &kf));
    OK(M(mouse, 11, Format *)(mouse, &mf));
    NEED(M(keyboard, 13, U, U)(keyboard, window, 7) == BAD);
    OK(M(keyboard, 13, U, U)(keyboard, window, 6));
    OK(M(mouse, 13, U, U)(mouse, window, 6));
    NEED(M(keyboard, 9, U, void *)(keyboard, 256, state) == NOT_ACQUIRED);
    Event events[16];
    U n = 16;
    OK(M(keyboard, 7)(keyboard));
    NEED(M(keyboard, 10, U, Event *, U *, U)(keyboard, 20, events, &n, 0) == 0x80040207);
    U buffer[] = {20, 16, 0, 0, 16};
    NEED(M(keyboard, 6, U, U *)(keyboard, 1, buffer) == 0x800700aa);
    OK(M(keyboard, 8)(keyboard));
    NEED(M(keyboard, 8)(keyboard) == 1);
    OK(M(keyboard, 6, U, U *)(keyboard, 1, buffer));
    OK(M(mouse, 6, U, U *)(mouse, 1, buffer));
    buffer[4] = 0;
    OK(M(mouse, 5, U, U *)(mouse, 1, buffer));
    NEED(buffer[4] == 16);
    U event = CreateEventA(0, 0, 0, 0);
    OK(M(keyboard, 12, U)(keyboard, event));
    OK(M(keyboard, 7)(keyboard));
    NEED(M(keyboard, 7)(keyboard) == 1);
    OK(M(mouse, 7)(mouse));

    // Hold A and the extended Up key. Only GetDeviceState reads messages.
    OutputDebugStringA("READY keys\n");
    U start = GetTickCount();
    do {
        NEED(GetTickCount() - start < 15000);
        Sleep(10);
        OK(M(keyboard, 9, U, void *)(keyboard, 256, state));
    } while (!(state[0x1e] & 128) || !(state[0xc8] & 128));
    NEED(WaitForSingleObject(event, 0) == 0 && !state[0x30] && !state[0x48]);
    OutputDebugStringA("READY release\n");
    start = GetTickCount();
    do {
        NEED(GetTickCount() - start < 15000);
        pump();
        Sleep(10);
        OK(M(keyboard, 9, U, void *)(keyboard, 256, state));
    } while (state[0x1e] | state[0xc8]);
    n = 16;
    OK(M(keyboard, 10, U, Event *, U *, U)(keyboard, 20, events, &n, 1)); // peek
    NEED(n == 4);
    n = 16;
    OK(M(keyboard, 10, U, Event *, U *, U)(keyboard, 20, events, &n, 0));
    NEED(n == 4 && events[0].offset == 0x1e && events[0].data == 128 && events[1].offset == 0xc8);
    NEED(events[2].data == 0 && events[3].data == 0 && events[3].sequence > events[0].sequence);
    n = 16;
    OK(M(keyboard, 10, U, Event *, U *, U)(keyboard, 20, events, &n, 0));
    NEED(!n);

    // From (400,300): +40,+25, right button, wheel up.
    I sum[3] = {0}, now[4];
    U down = 0;
    OK(M(mouse, 9, U, void *)(mouse, 16, now));
    OutputDebugStringA("READY mouse\n");
    start = GetTickCount();
    // Absolute pointer positions may round to a neighbouring pixel.
    while (sum[0] < 39 || sum[0] > 41 || sum[1] < 24 || sum[1] > 26 || sum[2] != 120 || !down) {
        NEED(GetTickCount() - start < 15000);
        pump();
        Sleep(10);
        OK(M(mouse, 9, U, void *)(mouse, 16, now));
        for (U i = 0; i < 3; ++i) sum[i] += now[i];
        down |= (now[3] >> 8) & 128;
        NEED(!(now[3] & 128));
    }
    n = 16;
    OK(M(mouse, 10, U, Event *, U *, U)(mouse, 20, events, &n, 0));
    I moved = 0;
    U pressed = 0;
    for (U i = 0; i < n; ++i) {
        if (events[i].offset == 0) moved += (I)events[i].data;
        if (events[i].offset == 13) pressed += events[i].data;
    }
    NEED(moved == sum[0] && pressed == 128);
    OK(M(mouse, 8)(mouse));

    // An exclusive mouse counts motion far beyond the edge of the screen.
    OK(M(mouse, 13, U, U)(mouse, window, 5));
    OK(M(mouse, 7)(mouse));
    OK(M(mouse, 9, U, void *)(mouse, 16, now));
    OutputDebugStringA("READY exclusive\n");
    I left = 0;
    start = GetTickCount();
    while (left > -2500) {
        NEED(GetTickCount() - start < 15000);
        pump();
        Sleep(10);
        OK(M(mouse, 9, U, void *)(mouse, 16, now));
        left += now[0];
    }
    OK(M(mouse, 8)(mouse));
    NEED(M(mouse, 2)(mouse) == 0 && M(keyboard, 2)(keyboard) == 0 && M(di, 2)(di) == 0);
    ExitProcess(0);
}
