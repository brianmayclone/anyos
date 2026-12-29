// SPDX-License-Identifier: MIT
// Put link32.exe and link64.exe together. Run each without arguments.
#include <windows.h>
#define CHECK(x) do { if (!(x)) ExitProcess(256 + __LINE__); } while (0)
#define MARK (WM_APP + 33)

static DWORD enqueue(void) {
    MSG msg;
    DWORD self = GetCurrentThreadId();
    PeekMessageW(&msg, NULL, 0, 0, PM_NOREMOVE);
    CHECK(self && PostThreadMessageW(self, MARK, self, 37));
    return self;
}

static void consume(DWORD self) {
    MSG msg;
    CHECK(PeekMessageW(&msg, NULL, MARK, MARK, PM_REMOVE));
    CHECK(msg.message == MARK && !msg.hwnd && msg.wParam == self && msg.lParam == 37);
    CHECK(!PeekMessageW(&msg, NULL, MARK, MARK, PM_REMOVE));
}

static DWORD WINAPI local(void *arg) {
    DWORD caller = *(DWORD *)arg;
    DWORD self = enqueue();
    CHECK(AttachThreadInput(self, caller, TRUE));
    consume(self);
    CHECK(AttachThreadInput(caller, self, FALSE));
    return 38;
}

static int child(DWORD self, const WCHAR *digits) {
    DWORD parent = 0;
    for (unsigned i = 0; i < 10; ++i) {
        CHECK(digits[i] >= '0' && digits[i] <= '9');
        parent = parent * 10 + digits[i] - '0';
    }
    CHECK(!digits[10] && parent && parent != self);
    for (int attach = 1; attach >= 0; --attach) {
        SetLastError(701);
        CHECK(!AttachThreadInput(self, parent, attach) && GetLastError() == ERROR_INVALID_PARAMETER);
        SetLastError(702);
        CHECK(!AttachThreadInput(parent, self, attach) && GetLastError() == ERROR_INVALID_PARAMETER);
    }
    consume(self);
    CHECK(parent < 0x10000000);
    return (int)(0x10000000 | parent);
}

int main(void) {
    DWORD self = enqueue();
    const WCHAR *cmd = GetCommandLineW();
    while (*cmd && !(cmd[0] == ' ' && cmd[1] == '#')) ++cmd;
    if (*cmd) return child(self, cmd + 2);

    DWORD code;
    HANDLE t = CreateThread(NULL, 0, local, &self, 0, NULL);
    CHECK(t && WaitForSingleObject(t, 10000) == WAIT_OBJECT_0);
    CHECK(GetExitCodeThread(t, &code) && code == 38 && CloseHandle(t));
    WCHAR path[MAX_PATH], line[] = L"link.exe #0000000000";
    DWORD n = GetModuleFileNameW(NULL, path, MAX_PATH);
    CHECK(n >= 10 && n < MAX_PATH && path[n-4] == '.');
    for (unsigned i = 0; i < 2; ++i) {
        path[n-6] = i ? '6' : '3';
        path[n-5] = i ? '4' : '2';
        DWORD value = self;
        for (int j = 19; j >= 10; --j, value /= 10) line[j] = '0' + value % 10;
        STARTUPINFOW startup = {.cb = sizeof startup};
        PROCESS_INFORMATION p;
        CHECK(CreateProcessW(path, line, NULL, NULL, FALSE, 0, NULL, NULL, &startup, &p));
        CHECK(WaitForSingleObject(p.hProcess, 30000) == WAIT_OBJECT_0);
        CHECK(GetExitCodeProcess(p.hProcess, &code) && code == (0x10000000 | self));
        CHECK(CloseHandle(p.hThread) && CloseHandle(p.hProcess));
    }
    consume(self);
    return 0;
}
