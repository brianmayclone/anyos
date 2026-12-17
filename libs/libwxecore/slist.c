// SPDX-License-Identifier: MIT
// x64 SLIST_HEADER stores depth and sequence in the low word and a
// 16-byte aligned entry pointer in the high word. Serialize by head so
// the previous node can safely be freed by the thread that removes it.
// Also works on x86-64 processors without CMPXCHG16B.
#include <stdint.h>
#include <stddef.h>
#define EXPORT __declspec(dllexport)
__declspec(dllimport) void Sleep(unsigned);

typedef struct Entry {
    struct Entry *next;
} Entry;

typedef struct {
    uint16_t depth;
    uint16_t sequence[3];
    Entry *first;
} Head;
_Static_assert(sizeof(Head) == 16 && offsetof(Head, first) == 8, "SLIST_HEADER ABI");

static unsigned char locks[128];
static unsigned char *stripe(Head *head) {
    return &locks[((uintptr_t)head >> 4) % sizeof locks];
}
static void acquire(Head *head) {
    while (__atomic_test_and_set(stripe(head), __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void release(Head *head) {
    __atomic_clear(stripe(head), __ATOMIC_RELEASE);
}

EXPORT void InitializeSListHead(Head *head) { *head = (Head){0}; }

EXPORT uint16_t QueryDepthSList(Head *head) {
    acquire(head);
    uint16_t depth = head->depth;
    release(head);
    return depth;
}

EXPORT Entry *InterlockedPushEntrySList(Head *head, Entry *entry) {
    acquire(head);
    Entry *old = head->first;
    entry->next = old;
    head->first = entry;
    ++head->depth;
    if (!++head->sequence[0] && !++head->sequence[1])
        ++head->sequence[2];
    release(head);
    return old;
}

EXPORT Entry *InterlockedPopEntrySList(Head *head) {
    acquire(head);
    Entry *old = head->first;
    if (old) {
        head->first = old->next;
        --head->depth;
    }
    release(head);
    return old;
}

EXPORT Entry *InterlockedFlushSList(Head *head) {
    acquire(head);
    Entry *old = head->first;
    head->first = NULL;
    head->depth = 0;
    release(head);
    return old;
}
