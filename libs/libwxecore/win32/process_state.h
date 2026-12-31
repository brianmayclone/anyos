// Working set, processor time and memory of processes, power requests, and
// waiting for an overlapped operation with a time limit.
u32 GetProcessId(uintptr_t);
int GetProcessTimes(uintptr_t, uint64_t *, uint64_t *, uint64_t *, uint64_t *);
int GetOverlappedResult(uintptr_t, void *, u32 *, int);
u32 WaitForSingleObjectEx(uintptr_t, u32, int);
uintptr_t CreateEventW(const void *, int, int, const u16 *);
u32 GetFileType(uintptr_t);
int SetEvent(uintptr_t);
int GlobalMemoryStatusEx(void *);
int K32EnumProcesses(u32 *, u32, u32 *);

// anyOS has no page file, so no page can leave the working set.
EXPORT int K32EmptyWorkingSet(uintptr_t process) {
    return process == UINTPTR_MAX || GetProcessId(process) ? 1 : fail(6);
}
EXPORT int QueryProcessCycleTime(uintptr_t process, uint64_t *cycles) {
    uint64_t created, ended, kernel, user;
    if (!cycles) return fail(87);
    if (!GetProcessTimes(process, &created, &ended, &kernel, &user)) return 0;
    *cycles = (kernel + user) * 100; // in nanoseconds, like QueryThreadCycleTime
    return 1;
}
EXPORT int K32GetPerformanceInfo(void *out, u32 bytes) {
    struct {
        u32 size, load;
        uint64_t total, available, commit, commit_free, space, space_free, extended;
    } memory = {.size = sizeof memory};
    struct {
        u32 size, unused;
        uint64_t committed, limit, peak, total, available, cache, kernel, paged, nonpaged, page;
        u32 handles, processes, threads, tail;
    } info = {.size = sizeof info, .page = 4096};
    if (!out || bytes < sizeof info) return fail(24);
    if (!GlobalMemoryStatusEx(&memory)) return 0;
    info.total = memory.total / 4096;
    info.available = memory.available / 4096;
    info.limit = memory.commit / 4096;
    info.committed = info.peak = (memory.commit - memory.commit_free) / 4096;
    u32 ids[640], used = 0;
    if (!K32EnumProcesses(ids, sizeof ids, &used)) return 0;
    info.processes = info.threads = used / 4; // no process without a thread
    for (u32 i = 0; i < sizeof info / 8; ++i) ((uint64_t *)out)[i] = ((const uint64_t *)&info)[i];
    return 1;
}

// OVERLAPPED: status, bytes, offset, event
EXPORT int GetOverlappedResultEx(uintptr_t file, volatile uint64_t *overlapped, u32 *bytes, u32 ms, int alertable) {
    if (!overlapped || !bytes) return fail(87);
    if (overlapped[0] == 0x103) {
        if (!ms) return fail(996);
        u32 result = WaitForSingleObjectEx(overlapped[3] ? overlapped[3] & ~(uint64_t)1 : file, ms, alertable);
        if (result == ~0u) return 0;
        if (result) return fail(result); // WAIT_TIMEOUT or WAIT_IO_COMPLETION
    }
    return GetOverlappedResult(file, (void *)overlapped, bytes, 0);
}

#include "application_restart.h"

EXPORT u32 RegisterApplicationRecoveryCallback(void *callback, void *context, u32 interval, u32 flags) {
    (void)context;
    return !callback || interval > 300000 || flags ? 0x80070057 : 0;
}
EXPORT u32 UnregisterApplicationRecoveryCallback(void) { return 0; }

