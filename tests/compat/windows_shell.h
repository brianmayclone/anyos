// SPDX-License-Identifier: MIT
// SHELLEXECUTEINFO uses native pointer width. Both parents open an i386
// child and verify that the process handle represents its actual lifetime.
typedef struct {
    unsigned size, mask;
    uintptr_t owner;
    const void *verb, *file, *args, *dir;
    int show;
    uintptr_t instance, list, class_name, class_key;
    unsigned hotkey;
    uintptr_t icon, process;
} TestShellInfo;
__declspec(dllimport) int __stdcall ShellExecuteExW(TestShellInfo *);
__declspec(dllimport) int __stdcall ShellExecuteExA(TestShellInfo *);

static int test_shell_launch(void) {
    TestShellInfo info;
    for (unsigned i = 0; i < sizeof info; i++)
        ((volatile unsigned char *)&info)[i] = 0;
    if (ShellExecuteExW(&info) || GetLastError() != 87)
        return 0;
    info.size = sizeof info;
    info.mask = 0x740;
    info.file = L"/system/bin/i386.exe";
    info.verb = L"runas";
    if (ShellExecuteExW(&info) || info.process || GetLastError() != 1155 || info.instance != 31)
        return 0;
    info.verb = L"OpEn";
    info.args = L"\"s x\"";
    info.dir = L"%SystemRoot%";
    unsigned exit_code;
    if (!ShellExecuteExW(&info) || info.instance <= 32 || !info.process ||
        WaitForSingleObject(info.process, 5000) || !GetExitCodeProcess(info.process, &exit_code) ||
        exit_code != 46 || !CloseHandle(info.process) || CloseHandle(info.process))
        return 0;
    info.verb = 0;
    info.mask = 0x40;
    info.args = "c";
    info.dir = 0;
    info.file = "missing-shell-launch-test.exe";
    if (ShellExecuteExA(&info) || info.process || info.instance != 2 || GetLastError() != 2)
        return 0;
    info.file = "/system/bin/i386.exe";
    info.mask = 0;
    return ShellExecuteExA(&info) && !info.process && info.instance > 32;
}
