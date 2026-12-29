// SPDX-License-Identifier: MIT
// A top-down DIB selected only during a window blit. Check presentation
// separately in the guest display at all DIB_* markers.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
typedef struct { U size, style; void *proc; int extra, more; H module, icon, cursor, brush; const W *menu, *name; H small; } Class;
typedef struct { H hwnd; U msg; H w; intptr_t l; U time; int x, y; U private; } Msg;
typedef struct { U size; int w, h; W planes, bits; U rest[6]; } Header;
API(void) ExitProcess(U);
API(void) OutputDebugStringA(const char *);
API(void) Sleep(U);
API(U) GetTickCount(void);
API(W) RegisterClassExW(const Class *);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(H) DefWindowProcW(H, U, H, H);
API(int) PeekMessageW(Msg *, H, U, U, U);
API(H) DispatchMessageW(const Msg *);
API(int) DestroyWindow(H);
API(H) GetDC(H);
API(int) ReleaseDC(H, H);
API(H) CreateCompatibleDC(H);
API(H) CreateDIBSection(H, const Header *, U, U **, H, U);
API(H) SelectObject(H, H);
API(int) BitBlt(H, int, int, int, int, H, int, int, U);
API(int) DeleteObject(H);
API(int) DeleteDC(H);
API(int) GdiFlush(void);

#ifdef READBACK
API(U) GetPixel(H, int, int);
static void check_display_dc(H dc, int pass) {
    // COLORREF has red in the low byte. Check both sides of each copy edge.
    U inside = pass ? 0x30c0f0 : 0x2840d8;
    CHECK(GetPixel(dc, 96, 48) == inside);
    CHECK(GetPixel(dc, 223, 127) == inside);
    CHECK(GetPixel(dc, 95, 48) == 0x2840d8);
    CHECK(GetPixel(dc, 96, 47) == 0x2840d8);
    CHECK(GetPixel(dc, 224, 127) == 0x2840d8);
    CHECK(GetPixel(dc, 223, 128) == 0x2840d8);
    CHECK(GetPixel(dc, 0, 199) == 0x2840d8);
    CHECK(GetPixel(dc, 0, 200) == 0xc06820);
}
#endif

static void pump(U ms) {
    U start = GetTickCount();
    do {
        Msg msg;
        while (PeekMessageW(&msg, 0, 0, 0, 1)) DispatchMessageW(&msg);
        Sleep(10);
    } while (GetTickCount() - start < ms);
}

#ifdef BLOCKING
API(H) SetTimer(H, H, U, void *);
API(int) KillTimer(H, H);
API(int) GetMessageW(Msg *, H, U, U);

static void wait_for_timer(H window) {
    CHECK(SetTimer(window, 7, 1500, 0) == 7);
    Msg msg;
    for (;;) {
        CHECK(GetMessageW(&msg, 0, 0, 0) == 1);
        if (msg.hwnd == window && msg.msg == 0x113 && msg.w == 7) break;
        DispatchMessageW(&msg);
    }
    CHECK(KillTimer(window, 7));
}
#endif

#ifdef ISOLATION
API(H) CreateThread(void *, H, U(__stdcall *)(void *), void *, U, U *);
API(U) WaitForSingleObject(H, U);
API(int) GetExitCodeThread(H, U *);
API(int) CloseHandle(H);

static U __stdcall empty_peek(void *arg) {
    (void)arg;
    Msg msg;
    return PeekMessageW(&msg, 0, 0x8100, 0x8100, 1);
}

#ifdef _WIN64
API(U) SetPixel(H, int, int, U);
static U __stdcall draw_one(void *arg) {
    return SetPixel((H)arg, 0, 0, 0x2840d8) != 0x2840d8;
}

// The owner's bit can still be queued after a successful explicit flush.
// A new write by a different thread must not be sent by that stale bit.
static void check_stale(H dc) {
    CHECK(SetPixel(dc, 0, 0, 0x30c0f0) == 0x30c0f0);
    CHECK(GdiFlush());
    H worker = CreateThread(0, 0, draw_one, (void *)dc, 0, 0);
    U code;
    CHECK(worker && !WaitForSingleObject(worker, 5000));
    CHECK(GetExitCodeThread(worker, &code) && !code);
    CHECK(CloseHandle(worker));
    CHECK(GetPixel(dc, 0, 0) == 0x2840d8);
    CHECK(!empty_peek(0));
    Sleep(500);
    OutputDebugStringA("DIB_STALE\n");
    Sleep(2000);
    CHECK(GdiFlush());
}
#endif

static void check_owner(int pass) {
    H worker = CreateThread(0, 0, empty_peek, 0, 0, 0);
    U code;
    CHECK(worker && !WaitForSingleObject(worker, 5000));
    CHECK(GetExitCodeThread(worker, &code) && !code);
    CHECK(CloseHandle(worker));
    Sleep(500);
    OutputDebugStringA(pass ? "DIB_OTHER_SECOND\n" : "DIB_OTHER_FIRST\n");
    Sleep(2000);
    CHECK(!empty_peek(0));
    Sleep(500);
    OutputDebugStringA(pass ? "DIB_OWNER_SECOND\n" : "DIB_OWNER_FIRST\n");
    Sleep(2000);
    for (U i = 0; i < 32; ++i) CHECK(!empty_peek(0));
}
#endif

enum { WIDTH = 640, HEIGHT = 400 };
void mainCRTStartup(void) {
    static const Class cls = {.size = sizeof(Class), .style = 0x20, .proc = DefWindowProcW, .name = L"DibWindow"};
    CHECK(RegisterClassExW(&cls));
    H window = CreateWindowExW(0, cls.name, L"DIB", 0x90000000, 80, 90, WIDTH, HEIGHT, 0, 0, 0, 0);
    CHECK(window);
    pump(250);
    H dc = GetDC(window), memory = CreateCompatibleDC(dc);
    CHECK(dc && memory);
    static const Header info = {40, WIDTH, -HEIGHT, 1, 32, {0}};
    U *pixels = 0;
    H bitmap = CreateDIBSection(dc, &info, 0, &pixels, 0, 0);
    CHECK(bitmap && pixels);
    for (int pass = 0; pass < 2; ++pass) {
        for (int y = 0; y < HEIGHT; ++y)
            for (int x = 0; x < WIDTH; ++x)
                pixels[y * WIDTH + x] = pass ? 0xf0c030 : y < 200 ? 0xd84028 : 0x2068c0;
        H previous = SelectObject(memory, bitmap);
        CHECK(previous);
        int x = pass ? 96 : 0, y = pass ? 48 : 0;
        CHECK(BitBlt(dc, x, y, pass ? 128 : WIDTH, pass ? 80 : HEIGHT, memory, x, y, 0xcc0020));
        CHECK(SelectObject(memory, previous) == bitmap);
#ifndef PUMP_ONLY
        CHECK(GdiFlush());
#endif
#ifdef READBACK
        check_display_dc(dc, pass);
#endif
#ifdef ISOLATION
        check_owner(pass);
#elif defined(BLOCKING)
        wait_for_timer(window);
#else
        pump(1500);
#endif
#ifdef READBACK
        check_display_dc(dc, pass);
#endif
        OutputDebugStringA(pass ? "DIB_PARTIAL\n" : "DIB_FULL\n");
        pump(2000);
    }
#if defined(ISOLATION) && defined(_WIN64)
    check_stale(dc);
#endif
    CHECK(ReleaseDC(window, dc));
    pump(1500);
    OutputDebugStringA("DIB_RELEASED\n");
    pump(2000);
    CHECK(DeleteObject(bitmap));
    CHECK(DeleteDC(memory));
    CHECK(DestroyWindow(window));
    ExitProcess(0);
}
