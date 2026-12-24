// SPDX-License-Identifier: MIT
// Requests to stay awake: handles, counts and the state of a thread.
typedef unsigned U;
typedef unsigned short W;
typedef __UINTPTR_TYPE__ H;
#define API __declspec(dllimport)
#define CALL __stdcall
typedef struct {
    U version, flags;
    const void *reason[3];
} Reason;
API H CALL PowerCreateRequest(const Reason *);
API int CALL PowerSetRequest(H, int);
API int CALL PowerClearRequest(H, int);
API U CALL SetThreadExecutionState(U);
API int CALL CloseHandle(H);
API U CALL GetLastError(void);
API H CALL CreateThread(void *, __SIZE_TYPE__, U(CALL *)(void *), void *, U, U *);
API U CALL WaitForSingleObject(H, U);
API int CALL GetExitCodeThread(H, U *);
API void CALL Sleep(U);
API const W *CALL GetCommandLineW(void);
API __declspec(noreturn) void CALL ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static U CALL other(void *unused) {
    (void)unused;
    return SetThreadExecutionState(0x80000001u);
}
void mainCRTStartup(void) {
    static const W text[] = u"test";
    Reason reason = {0, 1, {text}};
    CHECK(PowerCreateRequest(0) == (H)-1 && GetLastError() == 87);
    reason.flags = 4;
    CHECK(PowerCreateRequest(&reason) == (H)-1 && GetLastError() == 87);
    reason.flags = 1;
    H request = PowerCreateRequest(&reason);
    CHECK(request && request != (H)-1);
    CHECK(!PowerClearRequest(request, 1));
    CHECK(PowerSetRequest(request, 1) && PowerSetRequest(request, 1) && PowerSetRequest(request, 0));
    CHECK(PowerClearRequest(request, 1) && PowerClearRequest(request, 1) && !PowerClearRequest(request, 1));
    CHECK(!PowerSetRequest(request, 9) && GetLastError() == 87);
    CHECK(WaitForSingleObject(request, 0) == (U)-1);
    CHECK(PowerClearRequest(request, 0));
    // "hold" keeps the display on for a while, for a look from outside
    const W *line = GetCommandLineW();
    while (*line && !(line[0] == ' ' && line[1] == 'h')) ++line;
    if (*line) {
        CHECK(PowerSetRequest(request, 0));
        Sleep(100000);
    }
    CHECK(CloseHandle(request) && !PowerSetRequest(request, 1) && GetLastError() == 6);

    CHECK(SetThreadExecutionState(0x80000003u) == 0x80000000u);
    CHECK(SetThreadExecutionState(1) == 0x80000003u);
    H thread = CreateThread(0, 0, other, 0, 0, 0);
    U code;
    CHECK(thread && !WaitForSingleObject(thread, 10000) && GetExitCodeThread(thread, &code) && code == 0x80000000u);
    CHECK(SetThreadExecutionState(0x80000000u) == 0x80000003u);
    CHECK(SetThreadExecutionState(0x80000000u) == 0x80000000u);
    CHECK(!SetThreadExecutionState(8) && !SetThreadExecutionState(0x40));
    ExitProcess(0);
}
