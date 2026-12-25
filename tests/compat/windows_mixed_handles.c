// SPDX-License-Identifier: MIT
// Handles pass between a 32-bit and a 64-bit program with DuplicateHandle.
// Built for both; each starts the other one, whose path is its argument.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define I __declspec(dllimport)
#define S __stdcall
I int S CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
I const W *S GetCommandLineW(void);
I U S GetCurrentProcessId(void);
I H S OpenProcess(U, int, U);
I U S WaitForSingleObject(H, U);
I int S CloseHandle(H);
I H S CreateEventW(void *, int, int, const W *);
I int S SetEvent(H);
I U S GetLastError(void);
I int S GetExitCodeProcess(H, U *);
I int S DuplicateHandle(H, H, H, H *, U, int, U);
I H S CreateFileMappingW(H, void *, U, U, U, const W *);
I volatile uint64_t *S MapViewOfFile(H, U, U, U, uintptr_t);
I int S CreatePipe(H *, H *, void *, U);
I int S ReadFile(H, void *, U, U *, void *);
I int S WriteFile(H, const void *, U, U *, void *);
I __declspec(noreturn) void S ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
enum { READ = 0x80000000u, WRITE = 0x40000000u, ALL = 0x1f0003, CLOSE_SOURCE = 1, SAME_ACCESS = 2, DUP = 0x40 };
typedef struct { H process, thread; U pid, tid; } Child;
static const H self = UINTPTR_MAX;

void mainCRTStartup(void) {
    W *line = (W *)GetCommandLineW();
    while (*line && *line != ' ') ++line;
    while (*line == ' ') ++line;
    H ready = CreateEventW(0, 0, 0, L"Local\\WXEMixReady"), begun = CreateEventW(0, 0, 0, L"Local\\WXEMixBegun");
    volatile uint64_t *box = MapViewOfFile(CreateFileMappingW(self, 0, 4, 0, 4096, L"Local\\WXEMix"), 6, 0, 0, 0);
    CHECK(1, ready && begun && box);
    U n = 0;
    char data[16] = {0};
    if (*line == '+') { // the program that gets the handles
        H own = CreateEventW(0, 1, 0, 0), spare = CreateEventW(0, 1, 0, 0);
        box[0] = GetCurrentProcessId();
        box[1] = own;
        box[2] = spare;
        CHECK(2, SetEvent(begun) && !WaitForSingleObject(ready, 10000));
        CHECK(3, ReadFile((H)box[3], data, 4, &n, 0) && n == 4 && *(U *)data == 0x676e6970);
        CHECK(4, WriteFile((H)box[4], "pong", 4, &n, 0) && n == 4);
        CHECK(5, !WaitForSingleObject(own, 10000));          // set through the copy of the other program
        CHECK(6, !CloseHandle(spare));                       // closed by the other program
        CHECK(7, SetEvent((H)box[5]) && CloseHandle((H)box[5]));
        ExitProcess(41);
    }
    CHECK(9, *line);
    W command[4] = L"x +";
    U startup[26] = {sizeof(H) == 8 ? 104 : 68}, code;
    Child child;
    CHECK(10, CreateProcessW(line, command, 0, 0, 0, 0, 0, 0, startup, &child));
    CHECK(11, !WaitForSingleObject(begun, 20000));
    H there[2], back[2], copy = 0, own, spare = 0, mine = CreateEventW(0, 1, 0, 0);
    H other = OpenProcess(DUP, 1, (U)box[0]);
    CHECK(12, other && mine && CreatePipe(&there[0], &there[1], 0, 0) && CreatePipe(&back[0], &back[1], 0, 0));
    CHECK(13, DuplicateHandle(other, (H)box[1], self, &own, ALL, 0, 0) && own);
    CHECK(16, DuplicateHandle(self, there[0], other, &copy, READ, 0, CLOSE_SOURCE) && copy);
    box[3] = copy;
    CHECK(17, DuplicateHandle(self, back[1], other, &copy, WRITE, 0, CLOSE_SOURCE) && copy);
    box[4] = copy;
    CHECK(18, DuplicateHandle(self, mine, other, &copy, 0, 0, SAME_ACCESS) && copy);
    box[5] = copy;
    // Last, because a new handle takes the place of the closed one.
    CHECK(14, DuplicateHandle(other, (H)box[2], 0, 0, 0, 0, CLOSE_SOURCE));
    CHECK(15, !DuplicateHandle(other, (H)box[2], self, &spare, ALL, 0, 0) && GetLastError() == 6);
    CHECK(19, WriteFile(there[1], "ping", 4, &n, 0) && n == 4 && SetEvent(ready));
    CHECK(20, ReadFile(back[0], data, 16, &n, 0) && n == 4 && *(U *)data == 0x676e6f70);
    CHECK(21, SetEvent(own) && !WaitForSingleObject(mine, 10000));
    CHECK(22, !WaitForSingleObject(child.process, 10000) && GetExitCodeProcess(child.process, &code));
    CHECK(code, code == 41);
    CHECK(23, !ReadFile(back[0], data, 16, &n, 0) && GetLastError() == 109);
    ExitProcess(0);
}
