// SPDX-License-Identifier: MIT
// Memory of one process comes and goes on all processors at once. Regions of
// different threads share the 2 MiB that one page table covers, so tables
// empty and fill again all the time. No page may get lost, and new memory
// holds zeros. Short-lived threads do the same with their stacks.
typedef unsigned U;
typedef unsigned long long P;
#define IMPORT __declspec(dllimport)
IMPORT void *VirtualAlloc(void *, P, U, U);
IMPORT int VirtualFree(void *, P, U);
IMPORT P CreateThread(void *, P, U (*)(void *), void *, U, U *);
IMPORT U WaitForSingleObject(P, U);
IMPORT int GetExitCodeThread(P, U *);
IMPORT int CloseHandle(P);
IMPORT __declspec(noreturn) void ExitProcess(U);
enum { USERS = 12, ROUNDS = 6000, STARTERS = 4, STARTS = 1500 };

static U churn(void *arg) {
    P seed = (P)arg * 7919 + 1;
    for (U i = 0; i < ROUNDS; ++i) {
        seed = seed * 6364136223846793005ull + 1442695040888963407ull;
        P pages = 1 + (seed >> 40) % 40;
        volatile P *m = VirtualAlloc(0, pages * 4096, 0x3000, 4);
        if (!m) return 10;
        for (P n = 0; n < pages; ++n) {
            if (m[n * 512 + 5]) return 11; // not new memory
            m[n * 512 + 5] = seed + n;
        }
        for (P n = 0; n < pages; ++n)
            if (m[n * 512 + 5] != seed + n || m[n * 512 + 6]) return 12; // a page was lost
        if (!VirtualFree((void *)m, 0, 0x8000)) return 13;
    }
    return 1;
}

static U brief(void *arg) {
    volatile char deep[3000];
    deep[0] = (char)(P)arg;
    deep[2999] = 1;
    return deep[0] + deep[2999] ? 1 : 1;
}

static U starter(void *arg) {
    for (U i = 0; i < STARTS; ++i) {
        U code = 0;
        P t = CreateThread(0, 0, brief, arg, 0, 0);
        if (!t) return 20;
        if (WaitForSingleObject(t, 60000) || !GetExitCodeThread(t, &code) || code != 1 || !CloseHandle(t)) return 21;
    }
    return 1;
}

void start(void) {
    P threads[USERS + STARTERS];
    for (P i = 0; i < USERS + STARTERS; ++i)
        if (!(threads[i] = CreateThread(0, 0, i < USERS ? churn : starter, (void *)i, 0, 0))) ExitProcess(2);
    for (U i = 0; i < USERS + STARTERS; ++i) {
        U code = 0;
        if (WaitForSingleObject(threads[i], 120000)) ExitProcess(3);
        if (!GetExitCodeThread(threads[i], &code) || code != 1) ExitProcess(code ? code : 4);
    }
    ExitProcess(0);
}
