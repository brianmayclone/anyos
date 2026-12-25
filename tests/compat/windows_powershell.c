// SPDX-License-Identifier: MIT
// A setup program runs a script through powershell.exe. Needs PowerShell 7,
// see "wxe install-powershell". Exits with 0 or the line of the failed check.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
API(int) WriteFile(H, const void *, U, U *, void *);
API(int) ReadFile(H, void *, U, U *, void *);
API(int) DeleteFileW(const W *);
API(int) CloseHandle(H);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API(U) WaitForSingleObject(H, U);
API(int) GetExitCodeProcess(H, U *);
API(void) ExitProcess(U);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
#define SHELL L"C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"

static U run(const W *tail) {
    static W line[1024];
    static struct { U size; W *text[3]; U numbers[8]; uint16_t show, more; void *data; H handles[3]; } startup;
    struct { H process, thread; U ids[2]; } child;
    U n = 0, code = ~0u;
    for (const W *p = L"powershell.exe "; *p; ++p) line[n++] = *p;
    for (; *tail; ++tail) line[n++] = *tail;
    line[n] = 0;
    startup.size = sizeof startup;
    CHECK(CreateProcessW(SHELL, line, 0, 0, 1, 0, 0, 0, &startup, &child));
    CHECK(!WaitForSingleObject(child.process, 60000) && GetExitCodeProcess(child.process, &code));
    CloseHandle(child.thread), CloseHandle(child.process);
    return code;
}

void mainCRTStartup(void) {
    static const char script[] =
        "param([Parameter(Mandatory=$true)][String]$Text, [String]$Logfile)\r\n"
        "$machine = [Environment]::GetEnvironmentVariable('PROCESSOR_ARCHITECTURE', 'Machine')\r\n"
        "$root = [Environment]::GetEnvironmentVariable('WINDIR', 'Machine')\r\n"
        "$temp = [Environment]::GetEnvironmentVariable('TEMP', 'User')\r\n"
        "[IO.File]::WriteAllText($Logfile, \"$Text|$machine|$root|$(Test-Path $temp)\")\r\n"
        "exit 5\r\n";
    static const char expected[] = "a b;c|AMD64|C:\\Windows|True";
    char text[64];
    U n;
    H file = CreateFileW(L"C:\\wxe test.ps1", 0x40000000, 0, 0, 2, 0, 0);
    CHECK(file != (H)-1 && WriteFile(file, script, sizeof script - 1, &n, 0) && CloseHandle(file));
    // Three quotes stand for one within the command.
    CHECK(run(L"-NoLogo -NoProfile -Noninteractive -ExecutionPolicy Unrestricted -InputFormat None -Command "
              L"\"& \"\"\"C:\\wxe test.ps1\"\"\" -Text \"\"\"a b;c\"\"\" -Logfile \"\"\"C:\\wxe test.log\"\"\"; exit $LastExitCode\"") == 5);
    file = CreateFileW(L"C:\\wxe test.log", 0x80000000, 1, 0, 3, 0, 0);
    CHECK(file != (H)-1 && ReadFile(file, text, sizeof text, &n, 0) && CloseHandle(file));
    CHECK(n == sizeof expected - 1);
    for (U i = 0; i < n; ++i) CHECK(text[i] == expected[i]);
    CHECK(run(L"-NoProfile -ex bypass -File \"C:\\wxe test.ps1\" -Text x -Logfile \"C:\\wxe test.log\"") == 5);
    // Without a switch the rest is a command, and -Version selects an engine.
    CHECK(run(L"-Version 5.1 -NoP exit 3+4") == 7);
    CHECK(run(L"-psc missing.psc1") == 1);
    CHECK(DeleteFileW(L"C:\\wxe test.ps1") && DeleteFileW(L"C:\\wxe test.log"));
    ExitProcess(0);
}
