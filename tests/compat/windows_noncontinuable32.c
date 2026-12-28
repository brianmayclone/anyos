// SPDX-License-Identifier: MIT
// An x86 SEH filter cannot resume a noncontinuable software exception.
typedef unsigned U;
#define API __declspec(dllimport) __stdcall
API void RaiseException(U, U, U, const U *);
API __declspec(noreturn) void ExitProcess(U);
API U GetCurrentProcessId(void);
API U GetStdHandle(U);
API int WriteFile(U, const void *, U, U *, void *);
void *_exception_info(void);
#pragma intrinsic(_exception_info)

#define SOFTWARE 0xe0123456u
#define NONCONTINUABLE 1u

static int resume(const U *const *info) {
    if (!info || !info[0] || !info[1] || info[0][0] != SOFTWARE ||
        !(info[0][1] & NONCONTINUABLE))
        ExitProcess(10);

    static char marker[] = "SEH32_RESUME pid=0000000000\r\n";
    U pid = GetCurrentProcessId(), written = 0;
    for (int i = sizeof(marker) - 4; pid; --i, pid /= 10)
        marker[i] = '0' + pid % 10;
    if (!WriteFile(GetStdHandle((U)-11), marker, sizeof(marker) - 1, &written, 0) ||
        written != sizeof(marker) - 1)
        ExitProcess(11);
    return -1; // EXCEPTION_CONTINUE_EXECUTION
}

void mainCRTStartup(void) {
    __try {
        RaiseException(SOFTWARE, NONCONTINUABLE, 0, 0);
        ExitProcess(12);
    } __except (resume(_exception_info())) {
        ExitProcess(13);
    }
}
