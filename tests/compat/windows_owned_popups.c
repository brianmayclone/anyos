// SPDX-License-Identifier: MIT
// Owners of top-level windows, and popups that hide and show with them.
// PE32+ only: the 32-bit runtime does not keep owners. Exit 0, or the line.
#include <stdint.h>
#define API __declspec(dllimport)
typedef uintptr_t H;
typedef unsigned U;
typedef uint16_t W;
API __declspec(noreturn) void ExitProcess(U);
API U GetLastError(void);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API int DestroyWindow(H);
API int ShowWindow(H, int);
API int IsWindowVisible(H);
API int ShowOwnedPopups(H, int);
API H GetWindow(H, U);
API H SetWindowLongPtrW(H, int, H);
API H GetWindowLongPtrW(H, int);
typedef struct { U style; H (*proc)(H, U, H, H); int a, b; H instance, icon, cursor, brush; const W *menu, *name; } Class;
API W RegisterClassW(const Class *);
API H DefWindowProcW(H, U, H, H);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { OWNER = 4, HWNDPARENT = -8, OVERLAPPED = 0xcf0000, CHILD = 0x40000000 };

static H make(U style, H parent) {
    H h = CreateWindowExW(0, L"WxeOwned", L"owned", style, 50, 50, 300, 200, parent, 0, 0, 0);
    CHECK(h);
    return h;
}

void mainCRTStartup(void) {
    Class c = {.proc = DefWindowProcW, .name = L"WxeOwned"};
    CHECK(RegisterClassW(&c));
    H main = make(OVERLAPPED, 0), other = make(OVERLAPPED, 0);
    H seen = make(0x80000000u, main), never = make(OVERLAPPED, main), away = make(OVERLAPPED, main);
    H child = make(CHILD, main);
    ShowWindow(main, 5);
    ShowWindow(seen, 5);
    ShowWindow(away, 5);
    ShowWindow(away, 0);

    CHECK(!GetWindow(main, OWNER) && GetWindow(seen, OWNER) == main && GetWindow(never, OWNER) == main);
    CHECK(!GetWindow(child, OWNER) && GetWindow(main, 5) == child);

    // Showing brings back what was put away, not what was hidden anyway.
    CHECK(ShowOwnedPopups(main, 1) && IsWindowVisible(seen) && !IsWindowVisible(never) && !IsWindowVisible(away));
    CHECK(ShowOwnedPopups(main, 0) && !IsWindowVisible(seen) && !IsWindowVisible(never) && IsWindowVisible(main));
    CHECK(ShowOwnedPopups(main, 1) && IsWindowVisible(seen) && !IsWindowVisible(never) && !IsWindowVisible(away));
    ShowWindow(seen, 0);
    CHECK(ShowOwnedPopups(main, 1) && !IsWindowVisible(seen));

    // Another owner, none, and one that does not exist
    CHECK(SetWindowLongPtrW(seen, HWNDPARENT, other) == main && GetWindow(seen, OWNER) == other);
    CHECK(GetWindowLongPtrW(seen, HWNDPARENT) == other);
    CHECK(!SetWindowLongPtrW(seen, HWNDPARENT, 0x7ffffff0) && GetLastError() == 1400 && GetWindow(seen, OWNER) == other);
    CHECK(SetWindowLongPtrW(seen, HWNDPARENT, 0) == other && !GetWindow(seen, OWNER));
    CHECK(DestroyWindow(seen) && DestroyWindow(other) && DestroyWindow(main));
    ExitProcess(0);
}
