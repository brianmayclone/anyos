// SPDX-License-Identifier: MIT
// Put hold32.exe and hold64.exe together. Run each with a trailing +.
// No argument selects the child. CLIP_REPLACE overwrites the guest clipboard.
#include <windows.h>
#define CHECK(x) do { if (!(x)) ExitProcess(256 + __LINE__); } while (0)

#ifndef CLIP_REPLACE
static unsigned child(HWND h) {
    unsigned code = GetOpenClipboardWindow() ? 32 : 16;
    SetLastError(701);
    if (!OpenClipboard(h)) {
        CHECK(GetLastError() == ERROR_ACCESS_DENIED);
        return code;
    }
    CHECK(GetOpenClipboardWindow() == h);
    CHECK(CloseClipboard());
    return code + 1;
}
#endif

static DWORD run(WCHAR *path) {
    WCHAR line[] = L"probe.exe";
    STARTUPINFOW startup = {.cb = sizeof startup};
    PROCESS_INFORMATION process;
    CHECK(CreateProcessW(path, line, NULL, NULL, FALSE, 0, NULL, NULL, &startup, &process));
    CHECK(WaitForSingleObject(process.hProcess, 30000) == WAIT_OBJECT_0);
    DWORD code;
    CHECK(GetExitCodeProcess(process.hProcess, &code));
    CHECK(CloseHandle(process.hThread) && CloseHandle(process.hProcess));
    return code;
}

#ifdef CLIP_REPLACE
static UINT local;

static void put(UINT format, WCHAR c) {
    HGLOBAL data = GlobalAlloc(GMEM_MOVEABLE, 2 * sizeof(WCHAR));
    CHECK(data);
    WCHAR *p = GlobalLock(data);
    CHECK(p);
    p[0] = c;
    p[1] = 0;
    GlobalUnlock(data);
    CHECK(SetClipboardData(format, data) == data);
}

static void read_text(WCHAR expected) {
    HGLOBAL data = GetClipboardData(CF_UNICODETEXT);
    CHECK(data && GlobalSize(data) >= 2 * sizeof(WCHAR));
    const WCHAR *p = GlobalLock(data);
    CHECK(p && p[0] == expected && !p[1]);
    GlobalUnlock(data);
}

static unsigned child(HWND h) {
#ifdef CLIP_OVERLAP
    SetLastError(701);
    if (!OpenClipboard(h)) {
        CHECK(GetLastError() == ERROR_ACCESS_DENIED);
        return 16;
    }
#else
    CHECK(OpenClipboard(h));
#endif
    read_text('A');
    CHECK(EmptyClipboard());
    put(CF_UNICODETEXT, 'B');
    CHECK(CloseClipboard() && GetClipboardOwner() == h);
    return 18;
}

static unsigned pair(HWND h, WCHAR *path) {
    CHECK(OpenClipboard(h) && EmptyClipboard());
    put(local, 'P');
    put(CF_UNICODETEXT, 'A');
    CHECK(CloseClipboard() && GetClipboardOwner() == h);
    DWORD own = GetClipboardSequenceNumber();
    CHECK(OpenClipboard(h) && IsClipboardFormatAvailable(local));
    read_text('A');
#ifdef CLIP_OVERLAP
    DWORD held = run(path);
    CHECK(held == 16 || held == 18);
    CHECK(GetOpenClipboardWindow() == h && GetClipboardOwner() == h);
    CHECK(GetClipboardSequenceNumber() == own && IsClipboardFormatAvailable(local));
    read_text('A');
    CHECK(CloseClipboard());
    // If the writer was excluded, retry after release to verify its write path.
    if (held == 16) CHECK(run(path) == 18);
    unsigned mask = held == 18;
    CHECK(GetClipboardOwner() != h);
#else
    CHECK(CloseClipboard() && GetClipboardSequenceNumber() == own);
    CHECK(run(path) == 18);
    unsigned mask = GetClipboardOwner() == h;
#endif
    DWORD changed = GetClipboardSequenceNumber();
    CHECK(changed != own && OpenClipboard(h));
    if (IsClipboardFormatAvailable(local)) mask |= 2;
    read_text('B');
    CHECK(CloseClipboard() && GetClipboardSequenceNumber() == changed);
    return mask;
}
#else
static unsigned pair(HWND h, WCHAR *path) {
    CHECK(OpenClipboard(h) && GetOpenClipboardWindow() == h);
    DWORD held = run(path);
    CHECK(held == 16 || held == 17 || held == 32 || held == 33);
    CHECK(GetOpenClipboardWindow() == h && CloseClipboard());
    CHECK(!GetOpenClipboardWindow());
    CHECK(run(path) == 17);
    CHECK(OpenClipboard(h) && CloseClipboard());
    return (held & 1) | (held == 16 || held == 17 ? 2 : 0);
}

#endif

int main(void) {
#ifdef CLIP_REPLACE
    local = RegisterClipboardFormatW(L"ClipboardProcess.Marker");
    CHECK(local >= 0xc000);
#endif
    WNDCLASSW cls = {.lpfnWndProc = DefWindowProcW, .hInstance = GetModuleHandleW(NULL),
                     .lpszClassName = L"ClipboardProcess"};
    CHECK(RegisterClassW(&cls));
    HWND h = CreateWindowExW(0, cls.lpszClassName, L"", WS_POPUP, 0, 0, 80, 60,
                             NULL, NULL, cls.hInstance, NULL);
    CHECK(h);
    const WCHAR *line = GetCommandLineW();
    while (*line && !(line[0] == ' ' && line[1] == '+' && !line[2])) ++line;
    unsigned result;
    if (*line) {
        WCHAR path[MAX_PATH];
        DWORD n = GetModuleFileNameW(NULL, path, MAX_PATH);
        CHECK(n >= 10 && n < MAX_PATH && path[n - 4] == '.');
        path[n - 6] = '3';
        path[n - 5] = '2';
        result = pair(h, path);
        path[n - 6] = '6';
        path[n - 5] = '4';
        result |= pair(h, path) << 2;
    } else result = child(h);
    CHECK(DestroyWindow(h));
    return (int)result;
}
