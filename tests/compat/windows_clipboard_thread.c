// SPDX-License-Identifier: MIT
// Compare explicit clipboard and window cleanup with a worker returning.
#include <windows.h>
#define CHECK(x) do { if (!(x)) ExitProcess(256 + __LINE__); } while (0)

static HANDLE ready, finish;
static HWND window;
static const WCHAR name[] = L"ClipboardThread";

static DWORD WINAPI worker(void *cleanup) {
    window = CreateWindowExW(0, name, name, WS_POPUP, 0, 0, 80, 60,
                             NULL, NULL, GetModuleHandleW(NULL), NULL);
    CHECK(window && OpenClipboard(window) && EmptyClipboard());
    CHECK(SetEvent(ready));
    CHECK(WaitForSingleObject(finish, 10000) == WAIT_OBJECT_0);
    CHECK(GetOpenClipboardWindow() == window && GetClipboardOwner() == window);
    if (cleanup) {
        CHECK(CloseClipboard());
        CHECK(!GetOpenClipboardWindow() && GetClipboardOwner() == window);
        CHECK(DestroyWindow(window));
    }
    return 37;
}

static unsigned probe(int cleanup) {
    HANDLE thread = CreateThread(NULL, 0, worker, cleanup ? &ready : NULL, 0, NULL);
    CHECK(thread && WaitForSingleObject(ready, 10000) == WAIT_OBJECT_0);
    CHECK(GetOpenClipboardWindow() == window && GetClipboardOwner() == window);
    SetLastError(701);
    CHECK(!OpenClipboard(NULL) && GetLastError() == ERROR_ACCESS_DENIED);
    SetLastError(702);
    CHECK(!CloseClipboard() && GetLastError() == ERROR_CLIPBOARD_NOT_OPEN);
    SetLastError(703);
    CHECK(!EmptyClipboard() && GetLastError() == ERROR_CLIPBOARD_NOT_OPEN);
    CHECK(SetEvent(finish));
    CHECK(WaitForSingleObject(thread, 10000) == WAIT_OBJECT_0);
    DWORD code;
    CHECK(GetExitCodeThread(thread, &code) && code == 37 && CloseHandle(thread));
    HWND opened = GetOpenClipboardWindow(), owner = GetClipboardOwner();
    CHECK((!opened || opened == window) && (!owner || owner == window));
    unsigned mask = !!opened | (!!owner << 1) | (!!IsWindow(window) << 2);
    SetLastError(704);
    if (OpenClipboard(NULL)) {
        CHECK(EmptyClipboard() && !GetClipboardOwner() && CloseClipboard());
    } else {
        CHECK(GetLastError() == ERROR_ACCESS_DENIED);
        mask |= 8;
    }
    return mask;
}

int main(void) {
    WNDCLASSW cls = {.lpfnWndProc = DefWindowProcW, .hInstance = GetModuleHandleW(NULL),
                     .lpszClassName = name};
    CHECK(RegisterClassW(&cls));
    ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    finish = CreateEventW(NULL, FALSE, FALSE, NULL);
    CHECK(ready && finish);
    unsigned control = probe(1);
    CHECK(!(control & 8));
    unsigned result = probe(0);
    CHECK(CloseHandle(ready) && CloseHandle(finish));
    return (int)(control | (result << 4));
}
