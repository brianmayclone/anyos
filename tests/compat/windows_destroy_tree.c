// SPDX-License-Identifier: MIT
// Destroying a window ends its children too. WM_DESTROY goes from the parent
// down, WM_NCDESTROY back up. Until then each window keeps its process, thread,
// class, parent, place and data. Chromium asks for them. PE32 and PE32+.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#define CHECK(x) do { if (!(x)) { printf("line %d, error %lu\n", __LINE__, GetLastError()); fflush(stdout); ExitProcess(__LINE__); } } while (0)

enum { DEPTH = 4 };
static HWND window[DEPTH];
static RECT place[DEPTH];
static int order[DEPTH * 2 + 1], count, early;

static int level(HWND h) {
    for (int i = 0; i < DEPTH; ++i) if (window[i] == h) return i;
    return -1;
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_DESTROY || m == WM_NCDESTROY) {
        int i = level(h);
        CHECK(i >= 0 && count < DEPTH * 2);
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
        if (m == WM_DESTROY) CHECK(DestroyWindow(h) && IsWindow(h)); // no second round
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
    puts("destroy tree PASS");
    return 0;
}
