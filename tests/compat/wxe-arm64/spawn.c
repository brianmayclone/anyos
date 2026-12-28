// SPDX-License-Identifier: MIT
// Start native ARM64 Windows children using the public kernel32 ABI.
#include <stdint.h>
#include <stddef.h>

typedef uint32_t U32;
typedef uint16_t W;
typedef void *H;
typedef struct { U32 length; void *descriptor; int inherit; } Security;
typedef struct {
    U32 size;
    void *reserved, *desktop, *title;
    U32 x, y, width, height, columns, rows, fill, flags;
    W show, reserved_size;
    void *reserved_bytes;
    H in, out, err;
} Startup;
typedef struct { H process, thread; U32 pid, tid; } Child;
_Static_assert(sizeof(Security) == 24 && sizeof(Startup) == 104 &&
               offsetof(Startup, flags) == 60 && offsetof(Startup, out) == 88 &&
               sizeof(Child) == 24, "Win64 process ABI");

#define IMPORT __declspec(dllimport)
IMPORT int CreatePipe(H *, H *, Security *, U32);
IMPORT int SetHandleInformation(H, U32, U32);
IMPORT int CreateProcessW(const W *, W *, Security *, Security *, int, U32, void *,
                          const W *, Startup *, Child *);
IMPORT int CreateProcessA(const char *, char *, Security *, Security *, int, U32, void *,
                          const char *, Startup *, Child *);
IMPORT U32 WaitForSingleObject(H, U32);
IMPORT int GetExitCodeProcess(H, U32 *);
IMPORT H OpenThread(U32, int, U32);
IMPORT U32 ResumeThread(H);
IMPORT int TerminateProcess(H, U32);
IMPORT int ReadFile(H, void *, U32, U32 *, void *);
IMPORT int CloseHandle(H);
IMPORT __declspec(noreturn) void ExitProcess(U32);

enum { SUSPENDED = 4, UNICODE_ENVIRONMENT = 0x400, USE_STD_HANDLES = 0x100,
       TIMEOUT = 258, STILL_ACTIVE = 259 };

static void finish(Child *c, U32 expected, U32 failure) {
    U32 code = 0;
    if (WaitForSingleObject(c->process, 10000) || !GetExitCodeProcess(c->process, &code))
        ExitProcess(failure);
    if (!CloseHandle(c->thread) || !CloseHandle(c->process)) ExitProcess(failure + 1);
    if (code != expected) ExitProcess(code >= 91 && code <= 97 ? code : failure + 2);
}

static void wide(void) {
    static Startup si = {.size = sizeof(si), .flags = USE_STD_HANDLES};
    static W command[] = L"wxe-child.exe wide 42";
    static W environment[] = L"WXE_CHILD=wide\u03a9\0WXE_END=7\0";
    Security security = {sizeof(security), 0, 1};
    H reader, writer;
    if (!CreatePipe(&reader, &writer, &security, 0) ||
        !SetHandleInformation(reader, 1, 0)) ExitProcess(61);
    si.in = (H)-10; // WXE standard input pseudo-handle
    si.out = si.err = writer;
    Child c;
    if (!CreateProcessW(L"C:\\test\\wxe-child.exe", command, 0, 0, 1,
                        SUSPENDED | UNICODE_ENVIRONMENT, environment, L"C:\\Windows", &si, &c))
        ExitProcess(62);
    if (!CloseHandle(writer) || !c.process || !c.thread || c.thread == c.process ||
        !c.pid || !c.tid) ExitProcess(63);
    U32 code = 0;
    if (WaitForSingleObject(c.process, 0) != TIMEOUT ||
        !GetExitCodeProcess(c.process, &code) || code != STILL_ACTIVE) ExitProcess(64);
    if (ResumeThread(c.thread) != 1) ExitProcess(65);
    finish(&c, 37, 66);
    // The parent closed its writer before resuming the child. Only the
    // inherited handle could have supplied the bytes remaining in the pipe.
    static const char expected[] = "WXE child stdout";
    char output[32];
    U32 n = 0;
    if (!ReadFile(reader, output, sizeof(output), &n, 0) ||
        n != sizeof(expected) - 1 || !CloseHandle(reader)) ExitProcess(69);
    for (U32 i = 0; i < n; ++i)
        if (output[i] != expected[i]) ExitProcess(70);
}

static void ansi(void) {
    static Startup si = {.size = sizeof(si)};
    static char command[] = "wxe-child.exe ansi";
    static char environment[] = "WXE_CHILD=ascii\0";
    Child c;
    if (!CreateProcessA("C:\\test\\wxe-child.exe", command, 0, 0, 0, 0,
                        environment, "C:\\test", &si, &c)) ExitProcess(71);
    finish(&c, 38, 72);
    if (!CreateProcessA("C:\\test\\wxe-child.exe", command, 0, 0, 0, SUSPENDED,
                        environment, "C:\\test", &si, &c)) ExitProcess(80);
    H thread = OpenThread(2, 0, c.tid);
    if (!thread || ResumeThread(thread) != 1 || !CloseHandle(thread)) ExitProcess(81);
    finish(&c, 38, 82);

    // Keep the second child suspended so it cannot exit before termination.
    static char stop[] = "wxe-child.exe stop";
    if (!CreateProcessA("C:\\test\\wxe-child.exe", stop, 0, 0, 0, SUSPENDED,
                        0, "C:\\test", &si, &c)) ExitProcess(75);
    if (!TerminateProcess(c.process, 87)) ExitProcess(76);
    finish(&c, 87, 77);
}

void mainCRTStartup(void) {
    wide();
    ansi();
    ExitProcess(42);
}
