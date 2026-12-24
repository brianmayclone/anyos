// SPDX-License-Identifier: MIT
// Threads share a heap, slim locks and a list whose nodes come and go,
// while other threads start and end.
#include <stdint.h>
#define API __declspec(dllimport)
typedef uintptr_t H;
API void ExitProcess(unsigned);
API H CreateThread(void *, uintptr_t, unsigned (*)(void *), void *, unsigned, unsigned *);
API unsigned WaitForSingleObject(H, unsigned);
API int GetExitCodeThread(H, unsigned *);
API int CloseHandle(H);
API H GetProcessHeap(void);
API void *HeapAlloc(H, unsigned, uintptr_t);
API void *HeapReAlloc(H, unsigned, void *, uintptr_t);
API int HeapFree(H, unsigned, void *);
API uintptr_t HeapSize(H, unsigned, const void *);
API void AcquireSRWLockExclusive(void **);
API void ReleaseSRWLockExclusive(void **);
API void AcquireSRWLockShared(void **);
API void ReleaseSRWLockShared(void **);

enum { WORKERS = 6, KEEP = 64, ROUNDS = 12000 };
typedef struct Node { struct Node *next; uint64_t key, check; uint8_t tail[24]; } Node;
static H heap;
static void *list_lock;
static Node *list;
static volatile long bad;

static void fail(long code) { __sync_val_compare_and_swap(&bad, 0, code); }
static unsigned step(unsigned *s) { *s = *s * 1664525u + 1013904223u; return *s >> 8; }

static unsigned blocks(void *arg) {
    unsigned id = (unsigned)(uintptr_t)arg, seed = id * 7919 + 1;
    struct { uint8_t *p; unsigned n; uint8_t mark; } keep[KEEP];
    for (unsigned k = 0; k < KEEP; ++k) { keep[k].p = 0; keep[k].n = 0; }
    for (unsigned r = 0; r < ROUNDS && !bad; ++r) {
        unsigned k = step(&seed) % KEEP, n = step(&seed);
        n = n % 100 < 90 ? n / 100 % 300 + 1 : n / 100 % 9000 + 1;
        for (unsigned i = 0; keep[k].p && i < keep[k].n; ++i)
            if (keep[k].p[i] != keep[k].mark) { fail(10); return 0; }
        if (keep[k].p && step(&seed) % 4 == 0) {
            uint8_t *moved = HeapReAlloc(heap, 0, keep[k].p, n);
            if (!moved) { fail(11); return 0; }
            for (unsigned i = 0; i < n && i < keep[k].n; ++i)
                if (moved[i] != keep[k].mark) { fail(12); return 0; }
            keep[k].p = moved;
        } else {
            if (keep[k].p && !HeapFree(heap, 0, keep[k].p)) { fail(13); return 0; }
            keep[k].p = HeapAlloc(heap, 8, n); // HEAP_ZERO_MEMORY
            if (!keep[k].p || HeapSize(heap, 0, keep[k].p) < n) { fail(14); return 0; }
            for (unsigned i = 0; i < n; ++i)
                if (keep[k].p[i]) { fail(15); return 0; }
        }
        keep[k].n = n;
        keep[k].mark = (uint8_t)(step(&seed) | 1);
        for (unsigned i = 0; i < n; ++i) keep[k].p[i] = keep[k].mark;
    }
    for (unsigned k = 0; k < KEEP; ++k)
        if (keep[k].p) HeapFree(heap, 0, keep[k].p);
    return 0;
}

static unsigned nodes(void *arg) {
    unsigned seed = (unsigned)(uintptr_t)arg * 104729 + 3;
    for (unsigned r = 0; r < ROUNDS && !bad; ++r) {
        uint64_t key = step(&seed) % 97;
        if (step(&seed) % 3) {
            AcquireSRWLockShared(&list_lock);
            for (Node *n = list; n; n = n->next)
                if (n->check != ~n->key) { fail(20); break; }
            ReleaseSRWLockShared(&list_lock);
            continue;
        }
        AcquireSRWLockExclusive(&list_lock);
        Node **at = &list;
        while (*at && (*at)->key != key) at = &(*at)->next;
        if (*at) {
            Node *old = *at;
            if (old->check != ~key) fail(21);
            *at = old->next;
            old->check = 0;
            HeapFree(heap, 0, old);
        } else {
            Node *n = HeapAlloc(heap, 0, sizeof *n);
            if (!n) { fail(22); } else { n->key = key; n->check = ~key; n->next = list; list = n; }
        }
        ReleaseSRWLockExclusive(&list_lock);
    }
    return 0;
}

static unsigned brief(void *arg) {
    uint8_t *p = HeapAlloc(heap, 0, 40);
    if (p) { *(void **)p = arg; if (*(void **)p != arg) fail(30); HeapFree(heap, 0, p); }
    return 5;
}
static unsigned starter(void *arg) {
    for (unsigned r = 0; r < 150 && !bad; ++r) {
        unsigned code = 0;
        H t = CreateThread(0, 0, brief, arg, 0, 0);
        if (!t || WaitForSingleObject(t, 20000) || !GetExitCodeThread(t, &code) || code != 5) fail(31);
        if (t) CloseHandle(t);
    }
    return 0;
}

void mainCRTStartup(void) {
    H t[2 * WORKERS + 1];
    heap = GetProcessHeap();
    for (unsigned i = 0; i < WORKERS; ++i) {
        t[2 * i] = CreateThread(0, 0, blocks, (void *)(uintptr_t)(i + 1), 0, 0);
        t[2 * i + 1] = CreateThread(0, 0, nodes, (void *)(uintptr_t)(i + 1), 0, 0);
    }
    t[2 * WORKERS] = CreateThread(0, 0, starter, 0, 0, 0);
    for (unsigned i = 0; i <= 2 * WORKERS; ++i)
        if (!t[i] || WaitForSingleObject(t[i], 60000)) ExitProcess(2);
    ExitProcess((unsigned)bad);
}
