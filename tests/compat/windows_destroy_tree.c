// SPDX-License-Identifier: MIT
// Destroying a window ends its children too. WM_DESTROY goes from the parent
// down, WM_NCDESTROY back up. Until then each window keeps its process, thread,
// class, parent, place and data. Chromium asks for them. A window that ends
// itself again in WM_DESTROY hears both messages at once and is gone when that
// call returns. Word frees its data then. PE32 and PE32+.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#define CHECK(x) do { if (!(x)) { printf("line %d, error %lu\n", __LINE__, GetLastError()); fflush(stdout); ExitProcess(__LINE__); } } while (0)

enum { DEPTH = 4 };
static HWND window[DEPTH];
static RECT place[DEPTH];
static int order[DEPTH * 2 + 1], count, early, again = -1;

static int level(HWND h) {
    for (int i = 0; i < DEPTH; ++i) if (window[i] == h) return i;
    return -1;
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_DESTROY || m == WM_NCDESTROY) {
        int i = level(h);
        CHECK(i >= 0 && count < DEPTH * 2 + 1);
        order[count++] = m == WM_DESTROY ? i : i + 10;
        DWORD process = 0;
        CHECK(IsWindow(h));
        CHECK(GetWindowThreadProcessId(h, &process) == GetCurrentThreadId() && process == GetCurrentProcessId());
        WCHAR name[32];
        CHECK(GetClassNameW(h, name, 32) == 11 && !lstrcmpW(name, L"DestroyTree"));
        CHECK(GetParent(h) == (i ? window[i - 1] : NULL) && GetAncestor(h, GA_ROOT) == window[0]);
        RECT r;
        CHECK(GetWindowRect(h, &r) && EqualRect(&r, &place[i]));
        CHECK(GetWindowLongPtrW(h, GWLP_USERDATA) == i + 1);
        if (early && m == WM_DESTROY && !i) {
            // The child has not heard of its end yet, and hears of it now.
            CHECK(DestroyWindow(window[1]));
            CHECK(count == 1 + (DEPTH - 1) * 2 && !IsWindow(window[1]) && !IsWindow(window[3]));
        }
        if (m == WM_DESTROY && i == again) {
            again = -1;
            CHECK(DestroyWindow(h));
            CHECK(!IsWindow(h) && !IsWindow(window[DEPTH - 1]) && order[count - 1] == i + 10);
            CHECK(!GetWindowLongPtrW(h, GWLP_USERDATA) && !DestroyWindow(h));
            return 0;
        }
    }
    return DefWindowProcW(h, m, w, l);
}
static void create(void) {
    HINSTANCE self = GetModuleHandleW(NULL);
    count = 0;
    for (int i = 0; i < DEPTH; ++i) {
        window[i] = CreateWindowExW(0, L"DestroyTree", L"Tree", i ? WS_CHILD | WS_VISIBLE : WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                                    i ? 5 : 80, i ? 5 : 80, 300 - i * 40, 220 - i * 40, i ? window[i - 1] : NULL, NULL, self, NULL);
        CHECK(window[i]);
        SetWindowLongPtrW(window[i], GWLP_USERDATA, i + 1);
    }
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    for (int i = 0; i < DEPTH; ++i) CHECK(GetWindowRect(window[i], &place[i]));
}
static void expect(const int *wanted, int n) {
    CHECK(count == n);
    for (int i = 0; i < n; ++i) CHECK(order[i] == wanted[i]);
}
// The number of an ended window can go to a new one at once. A window opened
// between the inner and the outer end has to survive the outer one.
static HWND fresh, below, place_of;
static int told, last;
static LRESULT CALLBACK fresh_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_APP) return GetWindowLongPtrW(h, GWLP_USERDATA) + (LRESULT)w;
    if (m == WM_DESTROY) ++told;
    if (m == WM_NCDESTROY) ++last;
    return DefWindowProcW(h, m, w, l);
}
static LRESULT CALLBACK solo_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_NCDESTROY) ++last;
    if (m == WM_DESTROY && ++told == 1) {
        HINSTANCE self = GetModuleHandleW(NULL);
        CHECK(DestroyWindow(h) && told == 2 && last == 1 && !IsWindow(h));
        told = last = 0;
        fresh = CreateWindowExW(0, L"DestroyFresh", L"Fresh", WS_POPUP, 40, 40, 90, 70, place_of, NULL, self, NULL);
        CHECK(fresh);
        SetWindowLongPtrW(fresh, GWLP_USERDATA, 77);
        below = CreateWindowExW(0, L"DestroyFresh", L"", WS_CHILD, 1, 1, 9, 9, fresh, NULL, self, NULL);
        if (below) SetWindowLongPtrW(below, GWLP_USERDATA, 88);
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}
static void reuse(HWND parent) {
    told = last = 0;
    place_of = parent;
    HWND solo = CreateWindowExW(0, L"DestroySolo", L"Solo", WS_POPUP, 40, 40, 90, 70, parent, NULL, GetModuleHandleW(NULL), NULL);
    CHECK(solo && DestroyWindow(solo));
    CHECK(!told && !last && IsWindow(fresh) && (solo == fresh || !IsWindow(solo)));
    WCHAR name[32];
    CHECK(GetClassNameW(fresh, name, 32) == 12 && !lstrcmpW(name, L"DestroyFresh"));
    CHECK(GetWindowThreadProcessId(fresh, NULL) == GetCurrentThreadId());
    CHECK(SendMessageW(fresh, WM_APP, 1, 0) == 78);
    CHECK(!below || (IsWindow(below) && SendMessageW(below, WM_APP, 1, 0) == 89));
    int both = below ? 2 : 1;
    CHECK(DestroyWindow(fresh) && told == both && last == both && !IsWindow(fresh));
}
// Siblings: all windows hear WM_DESTROY before the first one is told that it is
// gone. The panes of an editor use each other until then.
static int panes_told, panes_gone;
static LRESULT CALLBACK pane_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_DESTROY) {
        ++panes_told;
        CHECK(!panes_gone);
    }
    if (m == WM_NCDESTROY) {
        CHECK(panes_told == 6 && !GetWindow(h, GW_CHILD));
        ++panes_gone;
    }
    return DefWindowProcW(h, m, w, l);
}
static void siblings(void) {
    HINSTANCE self = GetModuleHandleW(NULL);
    HWND frame = CreateWindowExW(0, L"DestroyPane", L"Frame", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 300, 200, NULL, NULL, self, NULL);
    CHECK(frame);
    HWND pane[5];
    for (int i = 0; i < 5; ++i) {
        pane[i] = CreateWindowExW(0, L"DestroyPane", L"", WS_CHILD | WS_VISIBLE, i * 20, 0, 20, 50, i == 3 ? pane[0] : frame, NULL, self, NULL);
        CHECK(pane[i]);
    }
    CHECK(DestroyWindow(frame) && panes_told == 6 && panes_gone == 6);
    for (int i = 0; i < 5; ++i) CHECK(!IsWindow(pane[i]));
}
int main(void) {
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"DestroyTree"};
    CHECK(RegisterClassW(&c));
    create();
    CHECK(DestroyWindow(window[0]));
    expect((int[]){0, 1, 2, 3, 13, 12, 11, 10}, 8);
    for (int i = 0; i < DEPTH; ++i) CHECK(!IsWindow(window[i]) && !DestroyWindow(window[i]));

    create(); // a part of the tree, then the rest
    CHECK(DestroyWindow(window[2]));
    expect((int[]){2, 3, 13, 12}, 4);
    CHECK(IsWindow(window[1]) && !IsWindow(window[2]) && !IsWindow(window[3]));
    count = 0;
    CHECK(DestroyWindow(window[0]));
    expect((int[]){0, 1, 11, 10}, 4);

    create();
    early = 1;
    CHECK(DestroyWindow(window[0]));
    expect((int[]){0, 1, 2, 3, 13, 12, 11, 10}, 8);
    early = 0;

    create();
    again = 0;
    CHECK(DestroyWindow(window[0]));
    expect((int[]){0, 0, 1, 2, 3, 13, 12, 11, 10}, 9);
    create();
    again = 1;
    CHECK(DestroyWindow(window[0]));
    expect((int[]){0, 1, 1, 2, 3, 13, 12, 11, 10}, 9);
    for (int i = 0; i < DEPTH; ++i) CHECK(!IsWindow(window[i]));

    c.lpfnWndProc = solo_proc, c.lpszClassName = L"DestroySolo";
    CHECK(RegisterClassW(&c));
    c.lpfnWndProc = fresh_proc, c.lpszClassName = L"DestroyFresh";
    CHECK(RegisterClassW(&c));
    for (int i = 0; i < 3; ++i) {
        reuse(NULL);
        reuse(HWND_MESSAGE);
    }
    c.lpfnWndProc = pane_proc, c.lpszClassName = L"DestroyPane";
    CHECK(RegisterClassW(&c));
    siblings();
    puts("destroy tree PASS");
    return 0;
}
