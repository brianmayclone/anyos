// SPDX-License-Identifier: MIT
// Run with no arguments in a writable directory. Only the child should abort.
#include <stdint.h>
typedef unsigned U;
#define I __declspec(dllimport)
#define CHECK(test) do { if (!(test)) ExitProcess(__LINE__); } while (0)
I __declspec(noreturn) void __stdcall ExitProcess(U);
I int __stdcall DeleteFileA(const char *);
I const char *__stdcall GetCommandLineA(void);
I U __stdcall GetModuleFileNameA(U, char *, U);
I int __stdcall CreateProcessA(const char *, char *, void *, void *, int, U, void *, const char *, void *, U *);
I U __stdcall WaitForSingleObject(U, U);
I int __stdcall GetExitCodeProcess(U, U *);
I int __stdcall CloseHandle(U);
I void *__acrt_iob_func(U);
I void *fopen(const char *, const char *);
I void *freopen(const char *, const char *, void *);
I U fread(void *, U, U, void *);
I int fclose(void *);
I int *_errno(void);
I void perror(const char *);
I void _wassert(const uint16_t *, const uint16_t *, U);

static const char path[] = "crt-diagnostic32.tmp";

static void child(void) {
    void *err = __acrt_iob_func(2);
    CHECK(err && freopen(path, "ab", err) == err);
    *_errno() = 13;
    perror("test %s");
    *_errno() = 22;
    perror("");
    *_errno() = -1;
    perror(0);
    _wassert(L"x % 3 == 2", L"unit.c", 4294967295u);
    ExitProcess(__LINE__);
}

void mainCRTStartup(void) {
    const char *args = GetCommandLineA();
    CHECK(args);
    for (; *args; ++args)
        if (*args == ' ' && args[1] == '/' && args[2] == 'C' && !args[3]) child();

    // Exclusive creation also guards against recursion if the argument is lost.
    void *f = fopen(path, "wbx");
    CHECK(f && !fclose(f));
    char image[512], cmd[] = "probe.exe /C";
    U len = GetModuleFileNameA(0, image, sizeof image);
    CHECK(len && len < sizeof image);
    static U startup[17] = {68};
    U process[4], code;
    CHECK(CreateProcessA(image, cmd, 0, 0, 0, 0, 0, 0, startup, process));
    CHECK(CloseHandle(process[1]) && !WaitForSingleObject(process[0], 20000));
    CHECK(GetExitCodeProcess(process[0], &code) && CloseHandle(process[0]));

    static const char expected[] = "test %s: Permission denied\nInvalid argument\nUnknown error\n"
                                   "Assertion failed: x % 3 == 2, file unit.c, line 4294967295\n";
    char got[sizeof expected];
    f = fopen(path, "rb");
    CHECK(f);
    U n = fread(got, 1, sizeof got, f);
    CHECK(!fclose(f) && DeleteFileA(path));
    CHECK(code == 3 && n == sizeof expected - 1);
    for (U i = 0; i < n; ++i) CHECK(got[i] == expected[i]);
    ExitProcess(0);
}
