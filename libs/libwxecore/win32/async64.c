// SPDX-License-Identifier: MIT
// PE32+ user APCs and extended file transfers. Transfers of files finish
// inline in the kernel, those of pipes may stay pending. Their completion
// routine runs in the next alertable wait.
#include "dispatcher.h"
typedef DispatchHandle ApcHandle;
DISPATCH_IMPORT u32 GetLastError(void);
DISPATCH_IMPORT u32 GetCurrentThreadId(void);
DISPATCH_IMPORT void *GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(void *, u32, uintptr_t);
DISPATCH_IMPORT int HeapFree(void *, u32, void *);
DISPATCH_IMPORT DispatchHandle CreateEventW(const void *, int, int, const u16 *);
DISPATCH_IMPORT int SetEvent(DispatchHandle);
DISPATCH_IMPORT int ReadFile(DispatchHandle, void *, u32, u32 *, void *);
DISPATCH_IMPORT int WxeWriteFile(DispatchHandle, const void *, u32, u32 *, void *);
u32 WaitForSingleObject(DispatchHandle, u32);

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
#define CloseHandle dispatch_close
#include "apc.h"

typedef struct {
    uint64_t status, bytes, offset;
    DispatchHandle event;
} Overlapped;
DISPATCH_IMPORT uintptr_t WxeNamedPipe(u32, uintptr_t, uintptr_t, const void *);
int submit_pipe_routine(uintptr_t, uintptr_t, void *, u32, void *, int, void *);
static int extended(DispatchHandle h, void *data, u32 n, Overlapped *ov, void *routine, int write) {
    if (!ov || !routine) return fail(87);
    uintptr_t ticket = h >> 24 == 0x52 && WxeNamedPipe(15, h, 0, NULL) ? WxeNamedPipe(8, h, 0, NULL) : 0;
    if (ticket) return submit_pipe_routine(h, ticket, data, n, ov, write, routine);
    // The event member belongs to the application in these calls.
    Overlapped record = {0, 0, ov->offset, 0};
    int ok = write ? WxeWriteFile(h, data, n, NULL, &record) : ReadFile(h, data, n, NULL, &record);
    ov->bytes = record.bytes;
    __atomic_store_n(&ov->status, record.status, __ATOMIC_RELEASE);
    return ok && queue_apc(GetCurrentThreadId(), routine, 1, 0, record.bytes, (uintptr_t)ov);
}
__declspec(dllexport) int ReadFileEx(DispatchHandle h, void *data, u32 n, Overlapped *ov, void *routine) {
    return extended(h, data, n, ov, routine, 0);
}
__declspec(dllexport) int WriteFileEx(DispatchHandle h, const void *data, u32 n, Overlapped *ov, void *routine) {
    return extended(h, (void *)data, n, ov, routine, 1);
}
