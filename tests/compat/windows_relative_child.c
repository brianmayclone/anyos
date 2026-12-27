// SPDX-License-Identifier: MIT
// CreateProcess with a plain file name as application: the program comes from
// the current directory, and the command line is passed on as it is. The last
// rounds start it from a program that keeps or has no standard streams, and
// with a first thread that waits until it is resumed, as overlays do.
// Exits with 0, or the number of the failed step.
#include <windows.h>
#include <stdio.h>
#include <wchar.h>

int main(void) {
    WCHAR path[MAX_PATH], value[8];
    if (GetEnvironmentVariableW(L"RELATIVE_CHILD", value, 8)) return 42;
    if (!GetModuleFileNameW(NULL, path, MAX_PATH)) return 1;
    WCHAR *name = wcsrchr(path, L'\\');
    if (!name) name = wcsrchr(path, L'/'); // started by its native path
    if (!name) return 2;
    *name++ = 0;
    if (!SetCurrentDirectoryW(path)) return 3;
    if (!SetEnvironmentVariableW(L"RELATIVE_CHILD", L"1")) return 4;
    static const WCHAR *const lines[] = {NULL, L"\"C:\\another place\\other.exe\" first", L"other.exe"};
    for (int i = 0; i < 6; ++i) {
        WCHAR line[64];
        STARTUPINFOW start = {.cb = sizeof start};
        PROCESS_INFORMATION child;
        if (i && i < 3) wcscpy(line, lines[i]);
        if (i == 3) SetHandleInformation(GetStdHandle(STD_INPUT_HANDLE), HANDLE_FLAG_INHERIT, 0);
        if (i == 4) CloseHandle(GetStdHandle(STD_INPUT_HANDLE));
        if (!CreateProcessW(name, i && i < 3 ? line : GetCommandLineW(), NULL, NULL, TRUE,
                            NORMAL_PRIORITY_CLASS | (i == 5 ? CREATE_SUSPENDED : 0), NULL, NULL, &start, &child)) {
            printf("%d: error %lu\n", i, GetLastError());
            return 10 + i;
        }
        if (i == 5) {
            if (GetThreadId(child.hThread) != child.dwThreadId) return 30;
            if (WaitForSingleObject(child.hProcess, 500) != WAIT_TIMEOUT) return 31;
            if (SuspendThread(child.hThread) != 1 || ResumeThread(child.hThread) != 2) return 32;
            if (WaitForSingleObject(child.hProcess, 200) != WAIT_TIMEOUT) return 33;
            if (ResumeThread(child.hThread) != 1) return 34;
        }
        DWORD code = 0;
        WaitForSingleObject(child.hProcess, 20000);
        GetExitCodeProcess(child.hProcess, &code);
        CloseHandle(child.hThread);
        CloseHandle(child.hProcess);
        if (code != 42) return 20 + i;
    }
    return 0;
}
