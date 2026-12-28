// SPDX-License-Identifier: MIT
// Threads of an x64 program on ARM64. Ends with 44.
typedef unsigned U32;
typedef unsigned long long U64;
#define IMPORT __declspec(dllimport)

IMPORT void *CreateThread(void *, U64, U32 (*)(void *), void *, U32, U32 *);
IMPORT U32 ResumeThread(void *);
IMPORT U32 WaitForSingleObject(void *, U32);
IMPORT int GetExitCodeThread(void *, U32 *);
IMPORT U32 GetCurrentThreadId(void);
IMPORT void ExitThread(U32);
IMPORT void SetLastError(U32);
IMPORT U32 GetLastError(void);
IMPORT int CloseHandle(void *);
IMPORT void Sleep(U32);
IMPORT void ExitProcess(U32);
IMPORT int library_variable(void);
IMPORT int library_change(int);
IMPORT int library_threads(void);
IMPORT int library_ended(void);

int _fltused;
enum { MANY = 8, ROUNDS = 200000, AGAIN = 300 };
static volatile U32 count, wrong, started;
static volatile double sums[MANY];

static double halves(U32 rounds) {
    double sum = 0;
    for (U32 i = 1; i <= rounds; i++) sum += 1.0 / i;
    return sum;
}

// All at once: shared memory, the thread variable of the library, last error.
static U32 work(void *number) {
    int own = (int)(U64)number;
    SetLastError(1000 + own);
    if (library_variable() != 7) __atomic_add_fetch(&wrong, 1, __ATOMIC_SEQ_CST);
    for (int i = 0; i < ROUNDS; i++) __atomic_add_fetch(&count, 1, __ATOMIC_SEQ_CST);
    sums[own] = halves(ROUNDS);
    Sleep(1);
    if (library_change(own) != 7 + own || GetLastError() != 1000u + own) __atomic_add_fetch(&wrong, 1, __ATOMIC_SEQ_CST);
    return own * 3;
}

static __declspec(noinline) void deep(int left) {
    volatile char room[600];
    room[0] = (char)left;
    if (left) deep(left - 1);
    else ExitThread(77);
    room[1] = room[0];
}
static U32 leaves(void *unused) {
    (void)unused;
    started = 1;
    deep(20);
    return 1;
}
static U32 short_one(void *unused) { (void)unused; return 5; }

static U32 result(void *thread) {
    U32 code = 0;
    if (WaitForSingleObject(thread, 60000) || !GetExitCodeThread(thread, &code)) return ~0u;
    CloseHandle(thread);
    return code;
}

void start(void) {
    void *threads[MANY];
    U32 id = 0;
    for (U64 i = 0; i < MANY; i++)
        if (!(threads[i] = CreateThread(0, 0, work, (void *)i, 0, &id)) || id == GetCurrentThreadId()) ExitProcess(1);
    for (U32 i = 0; i < MANY; i++)
        if (result(threads[i]) != i * 3) ExitProcess(2);
    if (count != MANY * ROUNDS || wrong) ExitProcess(3);
    double sum = halves(ROUNDS);
    for (int i = 0; i < MANY; i++)
        if (sums[i] != sum) ExitProcess(4);
    if (library_threads() != MANY || library_ended() != MANY || library_variable() != 7) ExitProcess(5);

    void *later = CreateThread(0, 0, leaves, 0, 4, 0);
    if (!later) ExitProcess(6);
    Sleep(50);
    if (started || ResumeThread(later) != 1 || result(later) != 77) ExitProcess(7);

    // Their memory has to come back.
    for (int i = 0; i < AGAIN; i++) {
        void *thread = CreateThread(0, 0, short_one, 0, 0, 0);
        if (!thread || result(thread) != 5) ExitProcess(8);
    }
    if (library_ended() != MANY + 1 + AGAIN) ExitProcess(9);
    ExitProcess(44);
}
