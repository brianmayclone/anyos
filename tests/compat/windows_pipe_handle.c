// SPDX-License-Identifier: MIT
// Ends of anonymous pipes pass to another process with DuplicateHandle.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define I __declspec(dllimport)
I int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
I U GetModuleFileNameW(H, W *, U);
I const W *GetCommandLineW(void);
I U WaitForSingleObject(H, U);
I int CloseHandle(H);
I H CreateEventW(void *, int, int, const W *);
I int SetEvent(H);
I U GetLastError(void);
I int GetExitCodeProcess(H, U *);
I int DuplicateHandle(H, H, H, H *, U, int, U);
I H CreateFileMappingW(H, void *, U, U, U, const W *);
I volatile uint64_t *MapViewOfFile(H, U, U, U, uintptr_t);
I int CreatePipe(H *, H *, void *, U);
I int ReadFile(H, void *, U, U *, void *);
I int WriteFile(H, const void *, U, U *, void *);
I int SetNamedPipeHandleState(H, const U *, const U *, const U *);
I U NtQueryInformationFile(H, uint64_t *, void *, U, U);
I __declspec(noreturn) void ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
enum { READ = 0x80000000u, WRITE = 0x40000000u, CLOSE_SOURCE = 1, SAME_ACCESS = 2 };
typedef struct { H process, thread; U pid, tid; } Child;
static const H self = UINTPTR_MAX;
static const W share[] = L"Local\\WXEPipeHandle", ready[] = L"Local\\WXEPipeReady";

void mainCRTStartup(void) {
    const W *line = GetCommandLineW();
    while (*line) ++line;
    H event = CreateEventW(0, 0, 0, ready);
    H map = CreateFileMappingW(self, 0, 4, 0, 4096, share);
    volatile uint64_t *box = MapViewOfFile(map, 6, 0, 0, 0);
    CHECK(1, event && box);
    U n = 0;
    char data[16] = {0};
    if (line[-1] == '+' && line[-2] == ' ') { // the process that gets the ends
        CHECK(2, !WaitForSingleObject(event, 10000));
        CHECK(3, ReadFile(box[0], data, 4, &n, 0) && n == 4 && *(U *)data == 0x676e6970);
        CHECK(4, WriteFile(box[1], "pong", 4, &n, 0) && n == 4);
        CHECK(5, !WriteFile(box[0], "x", 1, &n, 0) && !ReadFile(box[1], data, 1, &n, 0));
        ExitProcess(41); // its ends close with it
    }
    W path[260], command[4] = L"x +";
    U startup[26] = {104}, code;
    Child child;
    CHECK(10, GetModuleFileNameW(0, path, 260) && CreateProcessW(path, command, 0, 0, 0, 0, 0, 0, startup, &child));
    H there[2], back[2], copy = 0;
    CHECK(11, CreatePipe(&there[0], &there[1], 0, 0) && CreatePipe(&back[0], &back[1], 0, 0));
    // libuv sets the mode of an end and asks for its direction.
    U access, wait = 0, message = 2;
    uint64_t io[2];
    CHECK(24, SetNamedPipeHandleState(there[0], &wait, 0, 0) && SetNamedPipeHandleState(there[1], &wait, 0, 0));
    CHECK(25, !SetNamedPipeHandleState(there[0], &message, 0, 0) && GetLastError() == 87);
    CHECK(26, !NtQueryInformationFile(there[0], io, &access, 4, 8) && (access & 3) == 1 && io[1] == 4);
    CHECK(27, !NtQueryInformationFile(there[1], io, &access, 4, 8) && (access & 3) == 2);
    CHECK(28, NtQueryInformationFile(there[1], io, &access, 3, 8) == 0xc0000004u);
    CHECK(29, NtQueryInformationFile(0x7777, io, &access, 4, 8) >> 30 == 3);
    // An end has the rights of its direction only.
    CHECK(12, !DuplicateHandle(self, there[1], child.process, &copy, READ, 0, 0) && GetLastError() == 5);
    CHECK(13, !DuplicateHandle(self, there[1], self, &copy, READ, 0, 0) && GetLastError() == 5);
    CHECK(14, DuplicateHandle(self, there[1], self, &copy, WRITE, 0, 0) && CloseHandle(copy));
    CHECK(15, DuplicateHandle(self, there[0], child.process, &copy, READ, 0, CLOSE_SOURCE) && copy);
    box[0] = copy;
    CHECK(16, !CloseHandle(there[0]));
    CHECK(17, DuplicateHandle(self, back[1], child.process, &copy, 0, 0, SAME_ACCESS) && copy);
    box[1] = copy;
    CHECK(18, CloseHandle(back[1]));
    CHECK(19, WriteFile(there[1], "ping", 4, &n, 0) && n == 4);
    SetEvent(event);
    CHECK(20, ReadFile(back[0], data, 16, &n, 0) && n == 4 && *(U *)data == 0x676e6f70);
    CHECK(21, !WaitForSingleObject(child.process, 10000) && GetExitCodeProcess(child.process, &code));
    CHECK(code, code == 41);
    // Nobody else holds an end any more.
    CHECK(22, !ReadFile(back[0], data, 16, &n, 0) && GetLastError() == 109);
    CHECK(23, !WriteFile(there[1], "ping", 4, &n, 0));
    ExitProcess(0);
}
