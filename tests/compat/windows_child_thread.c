// SPDX-License-Identifier: MIT
// Destroying a window also destroys its children that belong to other threads.
// Each window procedure runs on the thread of its window. PE32 and PE32+.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#define CHECK(x) do { if (!(x)) { printf("line %d, error %lu\n", __LINE__, GetLastError()); fflush(NULL); ExitProcess(__LINE__); } } while (0)

static HWND parent, child, grandchild;
static HANDLE ready;
static DWORD child_tid;
static int together; // both threads close at the same time
enum { ASK = WM_APP, CLOSE_CHILD };
static volatile LONG order, child_destroy, child_final, grand_destroy, grand_final, parent_destroy, parent_final;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == ASK) return 42;
    if (m == CLOSE_CHILD) return DestroyWindow(h);
    if (m == WM_DESTROY || m == WM_NCDESTROY) {
        CHECK(GetCurrentThreadId() == GetWindowThreadProcessId(h, NULL));
        volatile LONG *slot = h == parent ? (m == WM_DESTROY ? &parent_destroy : &parent_final)
                            : h == child  ? (m == WM_DESTROY ? &child_destroy : &child_final)
                                          : (m == WM_DESTROY ? &grand_destroy : &grand_final);
        CHECK(!*slot); // once each
        *slot = InterlockedIncrement(&order);
        // The thread that waits in DestroyWindow answers the child.
        if (h == child && m == WM_DESTROY) CHECK(SendMessageW(parent, ASK, 0, 0) == 42 || together);
        if (h == child && m == WM_NCDESTROY) PostQuitMessage(7);
    }
    return DefWindowProcW(h, m, w, l);
}
static DWORD WINAPI worker(void *unused) {
    (void)unused;
    HINSTANCE self = GetModuleHandleW(NULL);
    child_tid = GetCurrentThreadId();
    child = CreateWindowExW(0, L"ChildThread", L"", WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN, 0, 0, 200, 100, parent, NULL, self, NULL);
    CHECK(child);
    grandchild = CreateWindowExW(0, L"ChildThread", L"", WS_CHILD | WS_VISIBLE, 0, 0, 100, 50, child, NULL, self, NULL);
    CHECK(grandchild);
    SetEvent(ready);
    MSG m;
    BOOL more;
    while ((more = GetMessageW(&m, NULL, 0, 0)) > 0) DispatchMessageW(&m);
    CHECK(!more && m.wParam == 7);
    return 0;
}
static void wait_for(HANDLE event) {
    DWORD end = GetTickCount() + 5000;
    for (;;) {
        DWORD now = GetTickCount();
        CHECK(now < end);
        if (MsgWaitForMultipleObjects(1, &event, FALSE, end - now, QS_ALLINPUT) == WAIT_OBJECT_0) return;
        MSG m;
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    }
}
int main(void) {
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"ChildThread"};
    CHECK(RegisterClassW(&c));
    for (int round = 0; round < 23; ++round) {
        together = round >= 3;
        order = child_destroy = child_final = grand_destroy = grand_final = parent_destroy = parent_final = 0;
        child = grandchild = NULL;
        parent = CreateWindowExW(0, L"ChildThread", L"Child of another thread", WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN,
                                 80, 80, 300, 200, NULL, NULL, c.hInstance, NULL);
        CHECK(parent);
        ready = CreateEventW(NULL, FALSE, FALSE, NULL);
        HANDLE thread = CreateThread(NULL, 0, worker, NULL, 0, NULL);
        CHECK(ready && thread);
        wait_for(ready);
        CHECK(GetWindowThreadProcessId(child, NULL) == child_tid && GetParent(child) == parent);
        if (together) {
            CHECK(PostMessageW(child, CLOSE_CHILD, 0, 0));
            for (volatile int wait = (round - 3) * 20000; wait; --wait) {}
        }
        DWORD begin = GetTickCount();
        CHECK(DestroyWindow(parent));
        CHECK(GetTickCount() - begin < 900); // nobody waited until the time was up
        CHECK((parent_destroy == 1 || (together && parent_destroy)) && parent_final && !IsWindow(parent));
        CHECK(together || (child_destroy > parent_destroy && grand_destroy > child_destroy)); // sent, so already handled
        wait_for(thread);                                                      // its loop ends with WM_NCDESTROY
        CHECK(child_final && grand_final && !IsWindow(child) && !IsWindow(grandchild));
        CloseHandle(thread);
        CloseHandle(ready);
    }
    puts("child threads PASS");
    fflush(NULL);
    return 0;
}
