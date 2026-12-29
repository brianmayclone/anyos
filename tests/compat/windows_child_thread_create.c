// SPDX-License-Identifier: MIT
// Compare creation before testing cross-thread destruction. The creating
// thread destroys each child while the main thread pumps its message queue.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#define CHECK(x) do { if (!(x)) ExitProcess(100 + __LINE__); } while (0)

static HWND parent;
static HINSTANCE instance;
static const WCHAR name[] = L"ChildThreadCreate";

static HWND top(void) {
    HWND h = CreateWindowExW(0, name, L"Parent", WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                             80, 80, 300, 200, NULL, NULL, instance, NULL);
    CHECK(h && GetWindowThreadProcessId(h, NULL) == GetCurrentThreadId());
    return h;
}

static unsigned attempt(unsigned index, HWND target) {
    HWND child = CreateWindowExW(0, name, L"", WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
                                  0, 0, 100, 50, target, NULL, instance, NULL);
    DWORD error = child ? 0 : GetLastError();
    BOOL owner = child && GetWindowThreadProcessId(child, NULL) == GetCurrentThreadId();
    BOOL linked = child && GetParent(child) == target;
    printf("CHILD %u created %d owner %d parent %d error %lu\n", index, child != NULL, owner, linked, error);
    fflush(NULL);
    if (child) CHECK(DestroyWindow(child));
    return child && owner && linked ? 0 : 1u << index;
}

static unsigned failures;
static volatile LONG finished;
static DWORD WINAPI worker(void *unused) {
    (void)unused;
    CHECK(GetWindowThreadProcessId(parent, NULL) != GetCurrentThreadId());
    failures |= attempt(1, parent);
    HWND own = top();
    failures |= attempt(2, own);
    failures |= attempt(3, parent);
    CHECK(DestroyWindow(own));
    InterlockedIncrement(&finished);
    return 0;
}

int main(void) {
    instance = GetModuleHandleW(NULL);
    WNDCLASSW cls = {.lpfnWndProc = DefWindowProcW, .hInstance = instance, .lpszClassName = name};
    CHECK(RegisterClassW(&cls));
    parent = top();
    failures = attempt(0, parent);
    HANDLE thread = CreateThread(NULL, 0, worker, NULL, 0, NULL);
    CHECK(thread);
    DWORD start = GetTickCount();
    for (;;) {
        DWORD elapsed = GetTickCount() - start;
        CHECK(elapsed < 15000);
        DWORD result = MsgWaitForMultipleObjects(1, &thread, FALSE, 15000 - elapsed, QS_ALLINPUT);
        if (result == WAIT_OBJECT_0) break;
        CHECK(result == WAIT_OBJECT_0 + 1);
        MSG msg;
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
    }
    CHECK(finished == 1);
    CHECK(CloseHandle(thread));
    CHECK(DestroyWindow(parent));
    return failures;
}
