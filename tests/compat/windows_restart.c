// SPDX-License-Identifier: MIT
// Process-local restart settings and the application policy API set.
// This test does not exit abnormally or attempt to restart the process.
#include <stdint.h>

typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef int (__stdcall *TerminationPolicy)(H, int *);
#define API __declspec(dllimport) __stdcall
#define CHECK(code, cond) do { if (!(cond)) ExitProcess(code); } while (0)
API __declspec(noreturn) void ExitProcess(U);
API U RegisterApplicationRestart(const W *, U);
API U UnregisterApplicationRestart(void);
API U GetApplicationRestartSettings(H, W *, U *, U *);
API H OpenProcess(U, int, U);
API U GetCurrentProcessId(void);
API int CloseHandle(H);
API H LoadLibraryW(const W *);
API void *GetProcAddress(H, const char *);

static void registration(void) {
    static const W command[] = L"/resume \"Gr\u00fcne Datei\"";
    enum { LENGTH = sizeof(command) / sizeof(W), FLAGS = 1 | 4 | 8 };
    W line[LENGTH + 1];
    U n = LENGTH, flags = 0;
    CHECK(1, GetApplicationRestartSettings(UINTPTR_MAX, line, &n, &flags) == 0x80070490u);
    CHECK(2, !RegisterApplicationRestart(command, FLAGS));
    n = 0;
    CHECK(3, !GetApplicationRestartSettings(UINTPTR_MAX, 0, &n, &flags) && n == LENGTH && flags == FLAGS);
    CHECK(16, GetApplicationRestartSettings(UINTPTR_MAX, 0, &n, 0) == 0x80070057u);
    H self = OpenProcess(0x410, 0, GetCurrentProcessId());
    CHECK(17, self && !GetApplicationRestartSettings(self, line, &n, 0) && n == LENGTH);
    CHECK(18, CloseHandle(self));
    // Capacity and required length are UTF-16 code units including the terminator.
    line[LENGTH - 1] = 0x1234;
    line[LENGTH] = 0xabcd;
    n = LENGTH - 1;
    CHECK(4, GetApplicationRestartSettings(UINTPTR_MAX, line, &n, &flags) == 0x8007007au);
    CHECK(5, n == LENGTH && line[LENGTH - 1] == 0x1234 && line[LENGTH] == 0xabcd);
    CHECK(6, RegisterApplicationRestart(L"/replace", 0x10) == 0x80070057u);
    flags = 0;
    CHECK(7, !GetApplicationRestartSettings(UINTPTR_MAX, line, &n, &flags));
    CHECK(8, n == LENGTH && flags == FLAGS && line[LENGTH] == 0xabcd);
    for (U i = 0; i < LENGTH; ++i) CHECK(9, line[i] == command[i]);

    CHECK(10, !RegisterApplicationRestart(0, 2));
    n = 0;
    CHECK(11, !GetApplicationRestartSettings(UINTPTR_MAX, 0, &n, &flags) && n == 1);
    line[0] = line[1] = 0x5678;
    flags = 0;
    CHECK(12, !GetApplicationRestartSettings(UINTPTR_MAX, line, &n, &flags));
    CHECK(13, n == 1 && flags == 2 && !line[0] && line[1] == 0x5678);
    CHECK(14, !UnregisterApplicationRestart());
    CHECK(15, GetApplicationRestartSettings(UINTPTR_MAX, line, &n, &flags) == 0x80070490u);
}

static void length_limit(void) {
    // The limit counts UTF-16 units including the terminator. End the
    // valid command with a surrogate pair and change the rejected prefix.
    static W command[1025], result[1025];
    for (U i = 0; i < 1021; ++i) command[i] = 'a' + i % 26;
    command[1021] = 0xd83d;
    command[1022] = 0xde80;
    CHECK(30, !RegisterApplicationRestart(command, 5));
    command[0] = '!';
    command[1023] = 'x';
    CHECK(31, RegisterApplicationRestart(command, 2) == 0x80070057u);
    U n = 0, flags = 0;
    CHECK(32, !GetApplicationRestartSettings(UINTPTR_MAX, 0, &n, &flags) && n == 1024 && flags == 5);
    result[1023] = result[1024] = 0xabcd;
    flags = 0;
    CHECK(33, !GetApplicationRestartSettings(UINTPTR_MAX, result, &n, &flags) && n == 1024 && flags == 5);
    for (U i = 0; i < 1021; ++i) CHECK(34, result[i] == 'a' + i % 26);
    CHECK(35, result[1021] == 0xd83d && result[1022] == 0xde80 && !result[1023] && result[1024] == 0xabcd);
    CHECK(36, !UnregisterApplicationRestart());
}

void mainCRTStartup(void) {
    registration();
    length_limit();
    H module = LoadLibraryW(L"api-ms-win-appmodel-runtime-l1-1-2.dll");
    CHECK(20, module);
    TerminationPolicy query = (TerminationPolicy)GetProcAddress(module, "AppPolicyGetProcessTerminationMethod");
    CHECK(21, query);
    int method = -1;
    CHECK(22, !query((H)-4, &method) && method == 0); // ExitProcess
    CHECK(23, query((H)-4, 0) == 87);
    CHECK(24, query(0, &method) == 87);
    ExitProcess(0);
}
