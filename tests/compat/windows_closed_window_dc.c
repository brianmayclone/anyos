// SPDX-License-Identifier: MIT
// Drawing to a window that is gone has to fail with ERROR_INVALID_WINDOW_HANDLE.
// Until DestroyWindow returns, the window is valid and drawing has no effect.
// Programs that draw on a thread of their own tell a window that closed in the
// meantime from other failures by this code.
// Exit code 0, or the number of the failed check (100 more on the second thread).
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define STD __stdcall
API void STD ExitProcess(U);
API U STD GetLastError(void);
API void STD SetLastError(U);
API H STD CreateThread(void *, uintptr_t, U(STD *)(void *), void *, U, U *);
API U STD WaitForSingleObject(H, U);
API H STD CreateCompatibleDC(H);
API int STD DeleteDC(H);
API H STD CreateBitmap(int, int, U, U, const void *);
API H STD SelectObject(H, H);
API int STD DeleteObject(H);
API U STD SetLayout(H, U);
API int STD IsWindow(H);
API H STD CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API int STD DestroyWindow(H);
API H STD GetDC(H);
API H STD GetWindowDC(H);
API H STD GetDCEx(H, H, U);
API int STD ReleaseDC(H, H);
API int STD GetClientRect(H, int *);
API int STD ClientToScreen(H, int *);
API int STD BitBlt(H, int, int, int, int, H, int, int, U);
API int STD PatBlt(H, int, int, int, int, U);
API U STD RegisterClassW(const void *);
API uintptr_t STD DefWindowProcW(H, U, uintptr_t, uintptr_t);
API int STD UpdateLayeredWindow(H, H, const int *, const int *, H, const int *, U, const void *, U);
#define CHECK(code, what) do { if (!(what)) ExitProcess(base + (code)); } while (0)
#define GONE(code, call) do { SetLastError(0); CHECK(code, !(call) && GetLastError() == 1400); } while (0)

static void draw_to_nothing(H window, U base) {
    int r[4];
    CHECK(1, !IsWindow(window));
    GONE(2, GetDC(window));
    GONE(3, GetWindowDC(window));
    GONE(4, GetDCEx(window, 0, 0));
    GONE(5, GetClientRect(window, r));
    GONE(6, ClientToScreen(window, r));
    H dc = CreateCompatibleDC(0);
    CHECK(7, dc);
    static const int extent[2] = {8, 8}, origin[2];
    static const uint8_t blend[4] = {0, 0, 255, 1};
    GONE(8, UpdateLayeredWindow(window, 0, 0, extent, dc, origin, 0, blend, 2));
    CHECK(9, DeleteDC(dc));
}
static U STD other_thread(void *window) {
    draw_to_nothing((H)window, 100);
    return 0;
}
// ---- while the window closes ----
static H early; // a DC from before
static H living; // a DC of a window that stays
// A bad call fails on a closing window exactly as on a living one.
static int bad_calls_fail(H dc, H memory) {
    static const U codes[] = {0xcc0020, 0x660046}; // SRCCOPY, SRCINVERT
    enum { FAR = 0x7ffffff0 };
    for (int i = 0; i < 2; ++i) {
        if (BitBlt(dc, 0, 0, 1, 1, 0, 0, 0, codes[i]) || BitBlt(dc, 0, 0, 1, 1, 0x7654321, 0, 0, codes[i])) return 0;
        if (BitBlt(dc, FAR, 0, 1, 1, memory, 0, 0, codes[i]) || BitBlt(dc, 0, 0, 1, 1, memory, 0, FAR, codes[i])) return 0;
        for (int w = -1; w < 1; ++w)
            if (!BitBlt(dc, 0, 0, w, 1, memory, 0, 0, codes[i]) != !BitBlt(living, 0, 0, w, 1, memory, 0, 0, codes[i])) return 0;
    }
    return !PatBlt(dc, FAR, 0, 1, 1, 0x42);
}
static int heard;
static U STD draw_while_closing(void *w) {
    const U base = 40;
    const H window = (H)w, memory = CreateCompatibleDC(0);
    const H bitmap = CreateBitmap(4, 4, 1, 32, 0), first = SelectObject(memory, bitmap);
    CHECK(0, memory && bitmap && first && IsWindow(window));
    CHECK(1, SetLayout(early, 0) != UINT32_MAX);
    CHECK(2, BitBlt(early, 0, 0, 1, 1, memory, 0, 0, 0xcc0020));
    H dc = GetDC(window);
    CHECK(3, dc && SetLayout(dc, 0) != UINT32_MAX);
    CHECK(4, BitBlt(dc, 0, 0, 1, 1, memory, 0, 0, 0xcc0020));
    CHECK(5, BitBlt(dc, 0, 0, 1, 1, memory, 0, 0, 0x660046)); // SRCINVERT
    CHECK(6, PatBlt(dc, 0, 0, 1, 1, 0x42)); // BLACKNESS
    CHECK(8, bad_calls_fail(living, memory));
    CHECK(9, bad_calls_fail(dc, memory));
    CHECK(10, bad_calls_fail(early, memory));
    ReleaseDC(window, dc);
    CHECK(7, SelectObject(memory, first) == bitmap && DeleteObject(bitmap) && DeleteDC(memory));
    return 0;
}
static uintptr_t STD procedure(H window, U message, uintptr_t w, uintptr_t l) {
    if (message == 2 || message == 0x82) { // WM_DESTROY, WM_NCDESTROY
        const U base = 0;
        H thread = CreateThread(0, 0, draw_while_closing, (void *)window, 0, 0);
        CHECK(30, thread && !WaitForSingleObject(thread, 10000));
        ++heard;
    }
    return DefWindowProcW(window, message, w, l);
}
typedef struct { U style; uintptr_t(STD *proc)(H, U, uintptr_t, uintptr_t); int extra[2]; H instance, icon, cursor, brush; const W *menu, *name; } Class;
static void close_while_drawing(void) {
    const U base = 0;
    static Class c = {.proc = procedure, .name = L"ClosedWindowDc"};
    CHECK(31, RegisterClassW(&c));
    H window = CreateWindowExW(0, c.name, L"Closing", 0x90000000, 10, 10, 120, 80, 0, 0, 0, 0);
    CHECK(32, window && (early = GetDC(window)) != 0);
    const H other = CreateWindowExW(0, L"STATIC", L"Living", 0x90000000, 10, 100, 120, 80, 0, 0, 0, 0);
    CHECK(35, other && (living = GetDC(other)) != 0);
    CHECK(33, PatBlt(early, 0, 0, 10, 10, 0x42));
    CHECK(34, DestroyWindow(window) && heard == 2);
    CHECK(36, ReleaseDC(other, living) && DestroyWindow(other));
}
void start(void) {
    const U base = 0;
    // The desktop and a living window keep working.
    H dc = GetDC(0);
    CHECK(20, dc && ReleaseDC(0, dc));
    H window = CreateWindowExW(0, L"STATIC", L"Closing", 0x90000000, 10, 10, 120, 80, 0, 0, 0, 0);
    CHECK(21, window && (dc = GetDC(window)) != 0);
    CHECK(22, SetLayout(dc, 0) != UINT32_MAX && ReleaseDC(window, dc));
    CHECK(23, DestroyWindow(window));
    draw_to_nothing(window, 0);
    H thread = CreateThread(0, 0, other_thread, (void *)window, 0, 0);
    CHECK(24, thread && !WaitForSingleObject(thread, 10000));
    draw_to_nothing(0x7654321, 200);
    close_while_drawing();
    ExitProcess(0);
}
