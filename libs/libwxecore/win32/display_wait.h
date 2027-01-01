// SPDX-License-Identifier: MIT
// D3DKMTWaitForSynchronizationObjectFromCpu. The kernel waits inside the call.
// With an event the call returns at once, and a thread of the program waits.
DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(uintptr_t, u32, void *);
DISPATCH_IMPORT uintptr_t __stdcall GetCurrentProcess(void);
DISPATCH_IMPORT int __stdcall DuplicateHandle(uintptr_t, uintptr_t, uintptr_t, uintptr_t *, u32, int, u32);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT int __stdcall SetEvent(uintptr_t);
DISPATCH_IMPORT uintptr_t __stdcall CreateThread(void *, size_t, u32(__stdcall *)(void *), void *, u32, u32 *);

typedef struct { u32 device, count; const u32 *fences; const uint64_t *values; uintptr_t event; u32 flags; } Waiting;
// Of our kernel, in the flags. LOOK: returns at once, with how often each fence went back in
// place of its value. SINCE: these numbers follow the values, and what came after them counts.
enum { WAIT_ANY = 1, LOOK = 1 << 30 };
static const u32 SINCE = 1u << 31;
enum { MOST_FENCES = 1024, SAME_ACCESS = 2, NO_MEMORY = 0xc0000017u, BAD_HANDLE = 0xc0000008u };
typedef struct { Waiting wait; uint64_t room[]; } Waiter;

static u32 __stdcall wait_for_card(void *data) {
    Waiter *w = data;
    uintptr_t event = w->wait.event;
    w->wait.event = 0;
    // Also after an error, or the program waits for ever. It sees it in the fence.
    kernel(CALL_WaitForSynchronizationObjectFromCpu, &w->wait);
    SetEvent(event);
    CloseHandle(event);
    HeapFree(GetProcessHeap(), 0, w);
    return 0;
}
u32 WIN(D3DKMTWaitForSynchronizationObjectFromCpu, 4) D3DKMTWaitForSynchronizationObjectFromCpu(const Waiting *wait) {
    if (!wait || !wait->event) return kernel(CALL_WaitForSynchronizationObjectFromCpu, (void *)wait);
    if (!wait->count || wait->count > MOST_FENCES || !wait->fences || !wait->values) return INVALID_PARAMETER;
    // The lists are the program's again when this returns.
    Waiter *w = HeapAlloc(GetProcessHeap(), 0, sizeof *w + wait->count * (2 * sizeof(uint64_t) + sizeof(u32)));
    if (!w) return NO_MEMORY;
    u32 *fences = (u32 *)(w->room + 2 * wait->count);
    for (u32 i = 0; i < wait->count; i++) w->room[i] = 0, fences[i] = wait->fences[i];
    w->wait = (Waiting){wait->device, wait->count, fences, w->room, 0, LOOK};
    uintptr_t self = GetCurrentProcess(), thread = 0;
    // It says whether all of them are right. The thread may only come to the kernel when a
    // fence has had its value and went back.
    u32 status = kernel(CALL_WaitForSynchronizationObjectFromCpu, &w->wait);
    if (status) return HeapFree(GetProcessHeap(), 0, w), status;
    for (u32 i = 0; i < wait->count; i++) w->room[wait->count + i] = w->room[i], w->room[i] = wait->values[i];
    w->wait.flags = (wait->flags & WAIT_ANY) | SINCE;
    status = BAD_HANDLE;
    if (DuplicateHandle(self, wait->event, self, &w->wait.event, 0, 0, SAME_ACCESS)) {
        thread = CreateThread(0, 0x10000, wait_for_card, w, 0, 0);
        if (thread) return CloseHandle(thread), 0;
        CloseHandle(w->wait.event);
        status = NO_MEMORY;
    }
    HeapFree(GetProcessHeap(), 0, w);
    return status;
}
