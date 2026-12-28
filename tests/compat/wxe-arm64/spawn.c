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
IMPORT int InitializeProcThreadAttributeList(void *, U32, U32, uintptr_t *);
IMPORT int UpdateProcThreadAttribute(void *, U32, uintptr_t, const void *, uintptr_t, void *, uintptr_t *);
IMPORT void DeleteProcThreadAttributeList(void *);
IMPORT H CreateJobObjectW(void *, const W *);
IMPORT int AssignProcessToJobObject(H, H);
IMPORT int SetInformationJobObject(H, U32, const void *, U32);
IMPORT int QueryInformationJobObject(H, U32, void *, U32, U32 *);
IMPORT H CreateNamedPipeW(const W *, U32, U32, U32, U32, U32, U32, Security *);
IMPORT H CreateFileW(const W *, U32, U32, Security *, U32, U32, H);
IMPORT int WriteFile(H, const void *, U32, U32 *, void *);
IMPORT int CreatePipe(H *, H *, Security *, U32);
IMPORT int SetHandleInformation(H, U32, U32);
IMPORT int CreateProcessW(const W *, W *, Security *, Security *, int, U32, void *,
                          const W *, Startup *, Child *);
IMPORT int CreateProcessA(const char *, char *, Security *, Security *, int, U32, void *,
                          const char *, Startup *, Child *);
IMPORT U32 WaitForSingleObject(H, U32);
IMPORT int GetExitCodeProcess(H, U32 *);
IMPORT U32 GetLastError(void);
IMPORT int DuplicateHandle(H, H, H, H *, U32, int, U32);
IMPORT int GetThreadPriority(H);
IMPORT int SetThreadPriority(H, int);
IMPORT int GetThreadContext(H, void *);
IMPORT int SetThreadContext(H, const void *);
IMPORT U32 WaitForMultipleObjects(U32, const H *, int, U32);
IMPORT U32 GetThreadId(H);
IMPORT int GetExitCodeThread(H, U32 *);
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
    if (code != expected)
        ExitProcess((code >= 91 && code <= 97) || (code >= 121 && code <= 126) || code == 131 ? code : failure + 2);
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
    H copy;
    if (!DuplicateHandle((H)-1, c.thread, (H)-1, &copy, 0, 0, 2) ||
        copy == c.thread || GetThreadId(copy) != c.tid) ExitProcess(101);
    H both[] = {copy, c.process};
    if (WaitForMultipleObjects(2, both, 0, 0) != TIMEOUT) ExitProcess(102);
    if (!SetThreadPriority(copy, 1) || GetThreadPriority(c.thread) != 1) ExitProcess(103);
    static _Alignas(16) U32 context[0x390 / 4];
    context[0] = 0x400001; // CONTEXT_ARM64 | CONTEXT_CONTROL
    if (!GetThreadContext(c.thread, context)) ExitProcess(104);
    if (!context[64] || !context[66]) ExitProcess(110);
    if (context[64] & 15) ExitProcess(111);
    if (!SetThreadContext(copy, context)) ExitProcess(105);
    if (ResumeThread(c.thread) != 1) ExitProcess(65);
    if (WaitForMultipleObjects(2, both, 1, 10000)) ExitProcess(106);
    finish(&c, 37, 66);
    if (!GetExitCodeThread(copy, &code) || code != 37 || !CloseHandle(copy)) ExitProcess(107);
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

static void streams(int extended) {
    static W name[] = L"\\\\.\\pipe\\WXE-ARM64-stdio";
    static W command[] = L"wxe-child.exe streams";
    Security security = {sizeof(security), 0, 1};
    H server = CreateNamedPipeW(name, 3, 0, 1, 4096, 4096, 5000, 0);
    if (server == (H)-1) ExitProcess(116);
    H client = CreateFileW(name, 0xc0000000, 0, &security, 3, 0, 0);
    if (client == (H)-1) ExitProcess(117);
    U32 n;
    if (!WriteFile(server, "A", 1, &n, 0) || n != 1) ExitProcess(118);
    struct { Startup si; void *attributes; } ex = {
        .si = {.size = sizeof(Startup), .flags = USE_STD_HANDLES,
               .in = client, .out = client, .err = client}
    };
    Child child;
    uintptr_t storage[16], bytes = 0;
    H selected = client;
    const W *app = L"C:\\test\\wxe-child.exe";
    U32 flags = extended ? 0x80000 : 0;
    if (extended) {
        if (InitializeProcThreadAttributeList(NULL, 1, 0, &bytes) || GetLastError() != 122 ||
            !bytes || bytes > sizeof storage) ExitProcess(132);
        if (!InitializeProcThreadAttributeList(storage, 1, 0, &bytes)) ExitProcess(133);
        if (UpdateProcThreadAttribute(storage, 0, 0x20007, &client, sizeof client, 0, 0) ||
            GetLastError() != 50) ExitProcess(134);
        if (UpdateProcThreadAttribute(storage, 0, 0x20002, &selected, 1, 0, 0) ||
            GetLastError() != 87) ExitProcess(135);
        if (!UpdateProcThreadAttribute(storage, 0, 0x20002, &selected, sizeof selected, 0, 0))
            ExitProcess(136);
        if (UpdateProcThreadAttribute(storage, 0, 0x20002, &selected, sizeof selected, 0, 0) ||
            GetLastError() != 698) ExitProcess(137);
        ex.attributes = storage;
        if (CreateProcessW(app, command, 0, 0, 1, flags, 0, 0, &ex.si, &child) ||
            GetLastError() != 87) ExitProcess(138);
        ex.si.size = sizeof ex;
        if (CreateProcessW(app, command, 0, 0, 0, flags, 0, 0, &ex.si, &child) ||
            GetLastError() != 87) ExitProcess(139);
        // An inheritable descriptor is a valid list entry but omits the pipe.
        H reader, writer;
        if (!CreatePipe(&reader, &writer, &security, 0)) ExitProcess(140);
        selected = reader;
        if (CreateProcessW(app, command, 0, 0, 1, flags, 0, 0, &ex.si, &child))
            ExitProcess(141);
        if (!CloseHandle(reader) || !CloseHandle(writer)) ExitProcess(142);
        selected = client;
    }
    if (!CreateProcessW(app, command, 0, 0, 1, flags, 0, 0, &ex.si, &child)
        || !CloseHandle(client)) ExitProcess(119);
    if (extended) DeleteProcThreadAttributeList(storage);
    finish(&child, 39, 127);
    for (char expected = 'B'; expected <= 'C'; ++expected) {
        char c;
        if (!ReadFile(server, &c, 1, &n, 0) || n != 1 || c != expected) ExitProcess(120);
    }
    if (!CloseHandle(server)) ExitProcess(130);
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
    H job = CreateJobObjectW(NULL, NULL);
    U32 limits[36] = {0}, size = 0;
    limits[4] = 0x3c00; // libuv silent breakaway, no crash UI, kill on close.
    if (!job || !SetInformationJobObject(job, 9, limits, sizeof limits)) ExitProcess(112);
    limits[4] = 0;
    if (!QueryInformationJobObject(job, 9, limits, sizeof limits, &size) ||
        size != sizeof limits || limits[4] != 0x3c00) ExitProcess(113);
    if (!AssignProcessToJobObject(job, c.process)) ExitProcess(114);
    H thread = OpenThread(2, 0, c.tid);
    if (!thread || ResumeThread(thread) != 1 || !CloseHandle(thread)) ExitProcess(81);
    finish(&c, 38, 82);
    if (!CloseHandle(job) || CloseHandle(job) || GetLastError() != 6) ExitProcess(115);

    // Keep the second child suspended so it cannot exit before termination.
    static char stop[] = "wxe-child.exe stop";
    if (!CreateProcessA("C:\\test\\wxe-child.exe", stop, 0, 0, 0, SUSPENDED,
                        0, "C:\\test", &si, &c)) ExitProcess(75);
    if (!TerminateProcess(c.process, 87)) ExitProcess(76);
    finish(&c, 87, 77);
}

void mainCRTStartup(void) {
    Startup si = {.size = sizeof(si)};
    Child c;
    if (CreateProcessW(L"C:\\test\\x86.exe", 0, 0, 0, 0, 0, 0, 0, &si, &c) ||
        GetLastError() != 216) ExitProcess(108);
    if (CreateProcessA("C:\\test\\x64.exe", 0, 0, 0, 0, 0, 0, 0, &si, &c) ||
        GetLastError() != 216) ExitProcess(109);
    wide();
    ansi();
    streams(0);
    streams(1);
    ExitProcess(42);
}
