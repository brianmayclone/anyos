// SPDX-License-Identifier: MIT
// Storage of the messages that wait in this process, oldest first. It grows
// with its content: Windows lets 10000 posted messages wait per thread. All
// of it is used under the lock of messages.c.
#pragma once
#ifdef _M_IX86
extern void *malloc(size_t);
extern void free(void *);
#define queue_alloc malloc
#define queue_free free
#else
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
#define queue_alloc(n) HeapAlloc(GetProcessHeap(), 0, n)
#define queue_free(p) HeapFree(GetProcessHeap(), 0, p)
#endif
static Message first_queue[LIMIT];
static Message *queue = first_queue, *queue_base = first_queue;
static u32 capacity = LIMIT; // from `queue` on

// Make sure that `more` messages fit in addition to the reserved ones.
static int queue_room(u32 more) {
    u32 needed = count + reserved + more;
    if (needed <= capacity)
        return 1;
    u32 total = capacity + (u32)(queue - queue_base);
    Message *target = queue_base;
    if (needed > total / 2) {
        target = queue_alloc(2 * total * sizeof(Message));
        if (!target)
            return 0;
        total *= 2;
    }
    for (u32 i = 0; i < count; ++i)
        target[i] = queue[i];
    if (target != queue_base && queue_base != first_queue)
        queue_free(queue_base);
    queue = queue_base = target;
    capacity = total;
    return 1;
}
static u32 queue_length(u32 tid) {
    u32 n = 0;
    for (u32 i = 0; i < count; ++i)
        n += queue[i].tid == tid;
    return n;
}
static void queue_remove(u32 i) {
    --count;
    if (!i) {
        ++queue;
        --capacity;
        return;
    }
    for (; i < count; ++i)
        queue[i] = queue[i + 1];
}
