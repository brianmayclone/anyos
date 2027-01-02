// SPDX-License-Identifier: MIT
// SetFocus tells the old and the new window, in this order and only on a
// change. Both widths. The exit code is 0 or the line that failed.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef intptr_t L;
typedef uint32_t U;
typedef wchar_t W;
API(__declspec(noreturn) void) ExitProcess(U);
API(H) GetModuleHandleW(const W *);
API(U) RegisterClassW(const void *);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(L) DefWindowProcW(H, U, H, L);
API(int) DestroyWindow(H);
API(int) IsWindow(H);
API(H) SetFocus(H);
API(H) GetFocus(void);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static H windows[4], redirect, doomed;
static U events[16], count;
static U number(H h) {
    for (U i = 0; i < 4; ++i) if (windows[i] == h) return i;
    return 8; // Unknown handles must be distinct from NULL (9).
}
// Message, window, other window: 712 is WM_SETFOCUS for 1 that comes from 2.
static L __stdcall proc(H h, U m, H w, L l) {
    if (m == 7 || m == 8) {
        if (count < 16) events[count++] = m * 100 + number(h) * 10 + (w ? number(w) : 9);
        if (m == 8 && redirect) {
            H to = redirect;
            redirect = 0;
            SetFocus(to);
        }
        if (m == 8 && doomed) {
            H gone = doomed;
            doomed = 0;
            DestroyWindow(gone);
        }
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}
static int heard(U n, U a, U b, U c) {
    const U want[] = {a, b, c};
    int ok = count == n;
    for (U i = 0; i < n && i < 3; ++i) ok &= events[i] == want[i];
    count = 0;
    return ok;
}
#ifdef TEST_CLIP
API(int) ClipCursor(const int *);
API(int) GetClipCursor(int *);
API(int) ShowCursor(int);
API(int) SetCursorPos(int, int);
API(int) GetCursorPos(int *);

// Read the relative cursor before another mouse event can adjust it.
static void check_clip(H child) {
    const int area[] = {60, 60, 360, 260}, small[] = {168, 115, 178, 125};
    const int outside[] = {-15, -16, -1, -1};
    int pos[2], bounds[4], original[4];
    CHECK(GetFocus() == child);
    CHECK(GetClipCursor(original));
    CHECK(ShowCursor(0) == -1);
    CHECK(ClipCursor(area) && SetCursorPos(160, 131));
    CHECK(GetCursorPos(pos) && pos[0] == 160 && pos[1] == 131);
    CHECK(ClipCursor(small));
    CHECK(GetCursorPos(pos) && pos[0] == 168 && pos[1] == 124);
    CHECK(!ClipCursor(outside) && GetClipCursor(bounds));
    for (U i = 0; i < 4; ++i) CHECK(bounds[i] == small[i]);
    CHECK(ClipCursor(area) && GetCursorPos(pos) && pos[0] == 168 && pos[1] == 124);
    CHECK(ClipCursor(0) && GetClipCursor(bounds));
    for (U i = 0; i < 4; ++i) CHECK(bounds[i] == original[i]);
    CHECK(ShowCursor(1) == 0 && GetFocus() == child);
}
#endif

void mainCRTStartup(void) {
    const struct { U style; void *proc; int a, b; H module, icon, cursor, brush; const W *menu, *name; }
        kind = {.proc = proc, .module = GetModuleHandleW(0), .name = L"FocusTest"};
    RegisterClassW(&kind);
    windows[0] = CreateWindowExW(0, kind.name, L"focus", 0x10cf0000, 60, 60, 300, 200, 0, 0, kind.module, 0);
    CHECK(windows[0]);
    SetFocus(windows[0]);
    CHECK(GetFocus() == windows[0]);
    for (int i = 1; i < 4; ++i)
        CHECK(windows[i] = CreateWindowExW(0, kind.name, L"", 0x50010000, 10, i * 30, 80, 20, windows[0], (H)i, kind.module, 0));
    SetFocus(windows[1]);
#ifdef TEST_CLIP
    check_clip(windows[1]);
#endif
    count = 0;
    SetFocus(windows[2]);
    CHECK(heard(2, 812, 721, 0) && GetFocus() == windows[2]);
    SetFocus(windows[2]);
    CHECK(heard(0, 0, 0, 0)); // nothing changed
    SetFocus(windows[1]);
    CHECK(heard(2, 821, 712, 0) && GetFocus() == windows[1]);
    // A top-level window that asks in every frame hears of it once.
    SetFocus(windows[0]);
    CHECK(count >= 1 && events[0] == 810);
    CHECK(GetFocus() == windows[0]);
    count = 0;
    for (int i = 0; i < 5; ++i) SetFocus(windows[0]);
    CHECK(heard(0, 0, 0, 0));
    SetFocus(windows[1]);
    CHECK(count == 2 && events[0] == 801 && events[1] / 10 == 71);
    count = 0;
    // The handler of the old window sends the focus elsewhere.
    redirect = windows[3];
    SetFocus(windows[2]);
    CHECK(count >= 2 && events[0] == 812 && GetFocus() == windows[3]);
    for (U i = 0; i < count; ++i) CHECK(events[i] / 10 != 72);
    count = 0;
    // It destroys the window that should get the focus.
    doomed = windows[2];
    SetFocus(windows[2]);
    CHECK(count == 1 && events[0] / 10 == 83 && !IsWindow(windows[2]));
    windows[2] = 0, count = 0;
    SetFocus(windows[1]);
    count = 0;
    H previous = SetFocus(0);
    CHECK(!GetFocus());
    CHECK(previous == windows[1]);
    CHECK(heard(1, 819, 0, 0));
    CHECK(!SetFocus(0) && !GetFocus());
    CHECK(heard(0, 0, 0, 0));
    CHECK(!SetFocus(windows[0]) && GetFocus() == windows[0]);
    CHECK(heard(1, 709, 0, 0));
    CHECK(SetFocus(0) == windows[0]);
    CHECK(heard(1, 809, 0, 0));
    CHECK(!GetFocus());
#ifndef TEST_CLIP
    // WM_ACTIVATE (WA_ACTIVE) preserves a focused descendant only within its own root.
    H other = CreateWindowExW(0, kind.name, L"other", 0x10cf0000, 390, 60, 300, 200, 0, 0, kind.module, 0);
    CHECK(other);
    SetFocus(windows[1]);
    CHECK(GetFocus() == windows[1]);
    count = 0;
    DefWindowProcW(windows[0], 6, 1, (L)other);
    CHECK(GetFocus() == windows[1] && heard(0, 0, 0, 0));
    DefWindowProcW(other, 6, 1, (L)windows[0]);
    CHECK(GetFocus() == other);
    CHECK(DestroyWindow(other));
#endif
    CHECK(DestroyWindow(windows[0]));
    ExitProcess(0);
}
