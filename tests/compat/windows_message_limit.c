// SPDX-License-Identifier: MIT
// 10000 posted messages can wait per thread, in order. A full queue of one
// thread leaves the others alone.
#define I __declspec(dllimport)
#define S __stdcall
typedef __SIZE_TYPE__ P;
typedef unsigned u32;
I void S ExitProcess(u32);
I u32 S GetLastError(void);
I u32 S GetCurrentThreadId(void);
I P S CreateThread(void *, P, u32(S *)(void *), void *, u32, u32 *);
I u32 S WaitForSingleObject(P, u32);
I int S GetExitCodeThread(P, u32 *);
typedef struct { P window; u32 message; P w, l; u32 time; int x, y; u32 more; } Msg;
I int S PeekMessageW(Msg *, P, u32, u32, u32);
I int S PostThreadMessageW(u32, u32, P, P);
static u32 main_thread;

static u32 S other(void *arg) {
    Msg m;
    (void)arg;
    PeekMessageW(&m, 0, 0, 0, 0);
    // The main thread is full, this one is not.
    if (PostThreadMessageW(main_thread, 0x401, 0, 0) || GetLastError() != 1816)
        return 1;
    if (!PostThreadMessageW(GetCurrentThreadId(), 0x402, 7, 0))
        return 2;
    return PeekMessageW(&m, 0, 0, 0, 1) && m.message == 0x402 && m.w == 7 ? 0 : 3;
}
static u32 test(void) {
    Msg m;
    u32 code = 99;
    main_thread = GetCurrentThreadId();
    PeekMessageW(&m, 0, 0, 0, 0);
    for (u32 round = 0; round < 2; ++round) {
        for (u32 i = 0; i < 10000; ++i)
            if (!PostThreadMessageW(main_thread, 0x401, i, round))
                return 1;
        if (PostThreadMessageW(main_thread, 0x401, 0, 0) || GetLastError() != 1816)
            return 2;
        P thread = CreateThread(0, 0, other, 0, 0, 0);
        if (!thread || WaitForSingleObject(thread, 20000) || !GetExitCodeThread(thread, &code) || code)
            return 10 + code;
        // They come out in order and make room for the next round.
        for (u32 i = 0; i < 10000; ++i)
            if (!PeekMessageW(&m, 0, 0x401, 0x401, 1) || m.message != 0x401 || m.w != i || m.l != round)
                return 3;
        if (PeekMessageW(&m, 0, 0x401, 0x401, 1))
            return 4;
    }
    return 0;
}
void mainCRTStartup(void) { ExitProcess(test()); }
