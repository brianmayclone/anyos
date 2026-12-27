// SPDX-License-Identifier: MIT
// Each phase publishes ordinary stores through just one Win32 mechanism.
// Do not use volatile or extra barriers for the payload itself.
typedef unsigned int DWORD;
typedef void *HANDLE;
#define IMPORT __declspec(dllimport)
IMPORT HANDLE CreateThread(void *, unsigned long long, DWORD (*)(void *), void *, DWORD, DWORD *);
IMPORT DWORD WaitForSingleObject(HANDLE, DWORD);
IMPORT int GetExitCodeThread(HANDLE, DWORD *);
IMPORT int CloseHandle(HANDLE);
IMPORT __declspec(noreturn) void ExitProcess(DWORD);
IMPORT void AcquireSRWLockExclusive(void **);
IMPORT void ReleaseSRWLockExclusive(void **);
IMPORT HANDLE CreateEventW(void *, int, int, const unsigned short *);
IMPORT int SetEvent(HANDLE);
IMPORT long InterlockedExchange(volatile long *, long);
IMPORT long InterlockedCompareExchange(volatile long *, long, long);

enum { SRW, EVENT, INTERLOCKED, PHASES };
enum { ROUNDS = 64, WORDS = 64, LIMIT = 10000000 };
typedef struct {
    void *lock;
    HANDLE event[2];
    long turn;
    DWORD payload[WORDS];
} Channel;

static Channel channels[PHASES];

static DWORD pattern(DWORD sequence, DWORD i) {
    return (sequence * 0x9e3779b9u) ^ (i * 0x85ebca6bu);
}

static int receive(Channel *c, DWORD phase, long side) {
    if (phase == EVENT) return WaitForSingleObject(c->event[side], 10000) == 0;
    for (DWORD i = 0; i < LIMIT; i++) {
        if (phase == SRW) {
            AcquireSRWLockExclusive(&c->lock);
            if (c->turn == side) return 1;
            ReleaseSRWLockExclusive(&c->lock);
        } else if (InterlockedCompareExchange(&c->turn, side, side) == side) {
            return 1;
        }
    }
    return 0;
}

static int publish(Channel *c, DWORD phase, long side) {
    if (phase == EVENT) return SetEvent(c->event[1 - side]);
    if (phase == INTERLOCKED) return InterlockedExchange(&c->turn, 1 - side) == side;
    c->turn = 1 - side;
    ReleaseSRWLockExclusive(&c->lock);
    return 1;
}

static void exchange(Channel *all, long side) {
    for (DWORD phase = 0; phase < PHASES; phase++) {
        Channel *c = &all[phase];
        // Side 0 sends first and consumes the final reply. Side 1 always
        // validates a complete request before writing the corresponding reply.
        for (DWORD seq = side; seq <= 2 * ROUNDS; seq += 2) {
            if (!receive(c, phase, side)) ExitProcess(90 + phase);
            if (seq) {
                for (DWORD i = 0; i < WORDS; i++)
                    if (c->payload[i] != pattern(seq, i)) ExitProcess(93 + phase);
            }
            if (seq == 2 * ROUNDS) {
                if (phase == SRW) ReleaseSRWLockExclusive(&c->lock);
                break;
            }
            for (DWORD i = 0; i < WORDS; i++) c->payload[i] = pattern(seq + 1, i);
            if (!publish(c, phase, side)) ExitProcess(96 + phase);
        }
    }
}

static DWORD worker(void *arg) {
    exchange(arg, 1);
    return 42;
}

void mainCRTStartup(void) {
    HANDLE *event = channels[EVENT].event;
    event[0] = CreateEventW(0, 0, 1, 0);
    event[1] = CreateEventW(0, 0, 0, 0);
    if (!event[0] || !event[1]) ExitProcess(99);
    HANDLE thread = CreateThread(0, 0, worker, channels, 0, 0);
    if (!thread) ExitProcess(100);
    exchange(channels, 0);
    DWORD code = 0;
    if (WaitForSingleObject(thread, 10000) || !GetExitCodeThread(thread, &code) ||
        code != 42) ExitProcess(101);
    if (!CloseHandle(thread) || !CloseHandle(event[0]) || !CloseHandle(event[1]))
        ExitProcess(102);
    ExitProcess(42);
}
