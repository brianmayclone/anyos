// SPDX-License-Identifier: MIT
// DuplicateHandle without a target process closes the source, as Go does with
// the ends of a pipe that a child has got. The exit code is the line of the
// first failed check.
typedef unsigned U;
typedef __UINTPTR_TYPE__ H;
#define API(type) __declspec(dllimport) type __stdcall
API(int) DuplicateHandle(H, H, H, H *, U, int, U);
API(int) CreatePipe(H *, H *, void *, U);
API(int) ReadFile(H, void *, U, U *, void *);
API(H) CreateEventW(void *, int, int, const unsigned short *);
API(int) SetEvent(H);
API(int) CloseHandle(H);
API(U) GetFileType(H);
API(U) GetLastError(void);
API(void) SetLastError(U);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { CLOSE_SOURCE = 1 };

void start(void) {
    const H self = (H)-1;
    H read, write;
    U done;
    char byte;
    CHECK(CreatePipe(&read, &write, 0, 0) && GetFileType(write) == 3);
    CHECK(!DuplicateHandle(self, write, 0, 0, 0, 0, 0));
    CHECK(DuplicateHandle(self, write, 0, 0, 0, 0, CLOSE_SOURCE));
    // Nobody can write any more, so the read ends instead of waiting.
    CHECK(!ReadFile(read, &byte, 1, &done, 0) && GetLastError() == 109);
    SetLastError(1);
    CHECK(!GetFileType(write) && GetLastError() == 6);
    CHECK(!DuplicateHandle(self, write, 0, 0, 0, 0, CLOSE_SOURCE) && GetLastError() == 6);
    H event = CreateEventW(0, 1, 0, 0);
    CHECK(SetEvent(event) && DuplicateHandle(self, event, 0, 0, 0, 0, CLOSE_SOURCE));
    CHECK(!SetEvent(event) && CloseHandle(read));
    ExitProcess(0);
}
