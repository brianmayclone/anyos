// SPDX-License-Identifier: MIT
// WM_LBUTTONDBLCLK for classes with CS_DBLCLKS only. The tester double-clicks
// the left half of the window, then the right half, within two minutes.
// Exit code 0, or the number of the line that failed.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t U;
typedef struct { unsigned style; U (__stdcall *proc)(U, unsigned, U, U); int extra, more; U instance, icon, cursor, brush; const char *menu, *name; } Class;
API(void) ExitProcess(unsigned);
API(unsigned) GetTickCount(void);
API(void) Sleep(unsigned);
API(uint16_t) RegisterClassA(const Class *);
API(U) CreateWindowExA(unsigned, const char *, const char *, unsigned, int, int, int, int, U, U, U, void *);
API(U) DefWindowProcA(U, unsigned, U, U);
API(int) PeekMessageA(void *, U, unsigned, unsigned, unsigned);
API(U) DispatchMessageA(const void *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static unsigned heard[2][4], seen[2];
static U left, right;
static U __stdcall window(U h, unsigned m, U w, U l) {
    const int side = h == right;
    if ((h == left || h == right) && m >= 0x201 && m <= 0x203 && seen[side] < 4) heard[side][seen[side]++] = m;
    return DefWindowProcA(h, m, w, l);
}
static void wait_for(int side) {
    U message[8];
    for (const unsigned start = GetTickCount(); seen[side] < 4; Sleep(5)) {
        CHECK(GetTickCount() - start < 60000);
        while (PeekMessageA(message, 0, 0, 0, 1)) DispatchMessageA(message);
    }
}
void start(void) {
    Class c = {.proc = window, .brush = 6, .name = "Plain"};
    CHECK(RegisterClassA(&c));
    c.style = 8, c.brush = 16, c.name = "Doubles"; // CS_DBLCLKS
    CHECK(RegisterClassA(&c));
    const U root = CreateWindowExA(0, "Plain", "Double click", 0x10cf0000, 200, 200, 420, 240, 0, 0, 0, 0);
    left = CreateWindowExA(0, "Doubles", "", 0x50000000, 0, 0, 200, 200, root, 1, 0, 0);
    right = CreateWindowExA(0, "Plain", "", 0x50000000, 200, 0, 200, 200, root, 2, 0, 0);
    CHECK(root && left && right);
    wait_for(0);
    CHECK(heard[0][0] == 0x201 && heard[0][1] == 0x202 && heard[0][2] == 0x203 && heard[0][3] == 0x202);
    wait_for(1);
    CHECK(heard[1][0] == 0x201 && heard[1][1] == 0x202 && heard[1][2] == 0x201 && heard[1][3] == 0x202);
    ExitProcess(0);
}
