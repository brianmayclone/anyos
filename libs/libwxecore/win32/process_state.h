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

// anyOS never sleeps by itself while a program runs. A request is an object
// of its own all the same, so a wrong handle still gives an error.
EXPORT uintptr_t PowerCreateRequest(const u32 *reason) {
    // POWER_REQUEST_CONTEXT_VERSION, then a simple or a detailed text
    if (!reason || reason[0] || (reason[1] != 1 && reason[1] != 2)) return fail(87), UINTPTR_MAX;
    uintptr_t request = CreateEventW(NULL, 1, 0, NULL);
    return request ? request : UINTPTR_MAX;
}
static int power_request(uintptr_t request, u32 type) {
    if (type > 3) return fail(87);
    return WaitForSingleObjectEx(request, 0, 0) == ~0u ? fail(6) : 1;
}
EXPORT int PowerSetRequest(uintptr_t request, u32 type) { return power_request(request, type); }
EXPORT int PowerClearRequest(uintptr_t request, u32 type) { return power_request(request, type); }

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

// Windows starts a crashed program again with this command line. anyOS leaves
// that to the user, the registration itself is checked and kept.
static u16 restart_line[1024];
static u32 restart_flags = ~0u;
EXPORT u32 RegisterApplicationRestart(const u16 *line, u32 flags) {
    u32 n = 0;
    if (flags & ~15u) return 0x80070057;
    while (line && line[n]) if (++n >= 1024) return 0x80070057;
    for (u32 i = 0; i < n; ++i) restart_line[i] = line[i];
    restart_line[n] = 0;
    restart_flags = flags;
    return 0;
}
EXPORT u32 UnregisterApplicationRestart(void) {
    restart_flags = ~0u;
    return 0;
}
EXPORT u32 GetApplicationRestartSettings(uintptr_t process, u16 *line, u32 *length, u32 *flags) {
    if (!length || (process != UINTPTR_MAX && !GetProcessId(process))) return 0x80070057;
    if (process != UINTPTR_MAX || restart_flags == ~0u) return 0x80070490; // not registered
    u32 n = 1;
    while (restart_line[n - 1]) ++n;
    u32 room = *length;
    *length = n;
    if (!line || room < n) return line ? 0x8007007a : 0;
    for (u32 i = 0; i < n; ++i) line[i] = restart_line[i];
    if (flags) *flags = restart_flags;
    return 0;
}
EXPORT u32 RegisterApplicationRecoveryCallback(void *callback, void *context, u32 interval, u32 flags) {
    (void)context;
    return !callback || interval > 300000 || flags ? 0x80070057 : 0;
}
EXPORT u32 UnregisterApplicationRecoveryCallback(void) { return 0; }

// Fault reports are never sent, so files and notes for them only get checked.
EXPORT u32 WerRegisterFile(const u16 *path, u32 type, u32 flags) {
    return !path || !*path || !type || type > 4 || flags & ~3u ? 0x80070057 : 0;
}
EXPORT u32 WerUnregisterFile(const u16 *path) { return path && *path ? 0 : 0x80070057; }
EXPORT u32 WerRegisterCustomMetadata(const u16 *key, const u16 *value) {
    return !key || !*key || !value ? 0x80070057 : 0;
}
EXPORT u32 WerUnregisterCustomMetadata(const u16 *key) { return key && *key ? 0 : 0x80070057; }
EXPORT u32 WerRegisterAdditionalProcess(u32 process, u32 thread) {
    (void)thread;
    return process ? 0 : 0x80070057;
}
EXPORT u32 WerUnregisterAdditionalProcess(u32 process) { return process ? 0 : 0x80070057; }
static u32 report_flags;
EXPORT u32 WerSetFlags(u32 flags) {
    report_flags = flags;
    return 0;
}
EXPORT u32 WerGetFlags(uintptr_t process, u32 *flags) {
    if (!flags || (process != UINTPTR_MAX && !GetProcessId(process))) return 0x80070057;
    *flags = process == UINTPTR_MAX ? report_flags : 0;
    return 0;
}

size_t wcstombs(char *, const u16 *, size_t);
// The number written includes the final zero. EINVAL 22, ERANGE 34.
EXPORT int wcstombs_s(size_t *written, char *out, size_t room, const u16 *text, size_t limit) {
    if (written) *written = 0;
    if (!text || (out && !room) || (!out && room)) return 22;
    if (out) *out = 0;
    size_t need = wcstombs(NULL, text, 0);
    if (need == ~(size_t)0) return 42;
    if (!out) {
        if (written) *written = need + 1;
        return 0;
    }
    // With _TRUNCATE as much as fits is a success with its own code.
    int cut = limit == ~(size_t)0;
    size_t want = need < limit ? need : limit;
    if (want >= room && !cut) return 34;
    size_t n = wcstombs(out, text, want < room ? want : room - 1);
    if (n > room - 1) n = room - 1;
    out[n] = 0;
    if (written) *written = n + 1;
    return cut && want >= room ? 80 : 0;
}
