// SPDX-License-Identifier: MIT
// WM_SIZE of a top-level window comes before SetWindowPos returns, also while
// it is hidden, and only once. The exit code is 0 or the number of the line.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define C __stdcall
typedef struct { U style; H(C *proc)(H, U, H, H); int cls, wnd; H inst, icon, cursor, brush; const W *menu, *name; } WC;
typedef struct { H h; U m; H w, l; U time; int x, y; U more; } Message;
API void C ExitProcess(U);
API H C GetModuleHandleW(const W *);
API W C RegisterClassW(const WC *);
API H C CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API H C DefWindowProcW(H, U, H, H);
API H C DispatchMessageW(const Message *);
API int C PeekMessageW(Message *, H, U, U, U);
API int C SetWindowPos(H, H, int, int, int, int, U);
API int C ShowWindow(H, int);
API int C GetClientRect(H, int *);
API void C Sleep(U);
#define CHECK(ok) do { if (!(ok)) ExitProcess(__LINE__); } while (0)

static int sizes, changes, swallow;
static U last;
static H C procedure(H h, U m, H w, H l) {
    if (m == 5) ++sizes, last = (U)l;
    if (m == 0x47) {
        ++changes;
        if (swallow) return 0;
    }
    return DefWindowProcW(h, m, w, l);
}
static void pump(void) {
    Message m;
    for (int i = 0; i < 30; ++i, Sleep(10))
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
}
static U client(H h) {
    int r[4] = {0};
    CHECK(GetClientRect(h, r));
    return (U)(r[2] | r[3] << 16);
}
static void resize(H h, int w, int height) {
    int before = sizes;
    U was = client(h);
    CHECK(SetWindowPos(h, 0, 0, 0, w, height, 0x16)); // SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE
    CHECK(client(h) != was);
    CHECK(sizes == before + 1);
    CHECK(last == client(h));
    CHECK(SetWindowPos(h, 0, 0, 0, w, height, 0x16) && sizes == before + 1);
}

void mainCRTStartup(void) {
    H instance = GetModuleHandleW(0);
    WC c = {.proc = procedure, .inst = instance, .brush = 6, .name = L"SizeAtOnce"};
    CHECK(RegisterClassW(&c));
    H h = CreateWindowExW(0, c.name, L"Size", 0x00cf0000, 60, 60, 300, 200, 0, 0, instance, 0);
    CHECK(h);
    for (int shown = 0; shown < 2; ++shown) {
        if (shown) {
            sizes = 0;
            ShowWindow(h, 5);
            CHECK(sizes == 1 && last == client(h));
        }
        pump();
        sizes = 0;
        resize(h, 360, 240);
        pump();
        CHECK(sizes == 1);
        // Reports of two sizes in a row must not bring the first one back.
        resize(h, 400, 260);
        resize(h, 440, 280);
        pump();
        CHECK(sizes == 3 && last == client(h));
    }
    // A program that handles WM_WINDOWPOSCHANGED does without WM_SIZE.
    swallow = 1, sizes = changes = 0;
    CHECK(SetWindowPos(h, 0, 0, 0, 380, 250, 0x16) && changes == 1 && !sizes);
    ExitProcess(0);
}
