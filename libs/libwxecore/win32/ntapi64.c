// SPDX-License-Identifier: MIT
// ntdll services for processes, threads, waits and memory on PE32+. They
// share the objects and the access checks of their Win32 counterparts.
#include "dispatcher.h"
#define OS __declspec(dllimport)
#define NTAPI __declspec(dllexport)

typedef uintptr_t Handle;
typedef struct { u16 length, capacity; u16 *text; } NtString;
typedef struct { u32 length; Handle root; const NtString *name; u32 flags; void *security, *quality; } NtAttributes;
typedef struct { Handle process, thread; } ClientId;

enum {
    NT_TIMEOUT = 0x102,
    NT_BAD_CLASS = 0xc0000003u,
    NT_SIZE_MISMATCH = 0xc0000004u,
    NT_FAULT = 0xc0000005u,
    NT_BAD_HANDLE = 0xc0000008u,
    NT_BAD_CID = 0xc000000bu,
    NT_BAD_ARG = 0xc000000du,
    NT_DENIED = 0xc0000022u,
    NT_BAD_TYPE = 0xc0000024u,
    NT_NO_TOKEN = 0xc000007cu,
    NT_NO_RESOURCES = 0xc000009au,
    NT_UNSUPPORTED = 0xc00000bbu,
    NT_BAD_ADDRESS = 0xc0000141u,
    OBJ_INHERIT = 2,
};
OS u32 GetLastError(void);
OS Handle OpenProcess(u32, int, u32);
OS Handle OpenThread(u32, int, u32);
OS u32 GetCurrentProcessId(void);
OS uintptr_t VirtualQuery(const void *, void *, uintptr_t);
OS Handle CreateFileMappingW(Handle, const void *, u32, u32, u32, const u16 *);
OS int UnmapViewOfFile(const void *);
void *MapViewOfFileEx(Handle, u32, u32, u32, uintptr_t, void *);
OS int SetEvent(Handle);
OS int ReleaseMutex(Handle);
OS int ReleaseSemaphore(Handle, int, int *);
int HeapDestroy(Handle);
u32 WaitForSingleObjectEx(Handle, u32, int);
u32 WaitForMultipleObjectsEx(u32, const Handle *, int, u32, int);
OS void GetSystemTimeAsFileTime(int64_t *);
int OpenProcessToken(Handle, u32, Handle *);
int OpenThreadToken(Handle, u32, int, Handle *);
int SetThreadToken(const Handle *, Handle);

static u32 last_status(void) {
    switch (GetLastError()) {
    case 5: return NT_DENIED;
    case 6: return NT_BAD_HANDLE;
    case 4: case 8: case 14: return NT_NO_RESOURCES;
    case 50: case 120: return NT_UNSUPPORTED;
    case 998: return NT_FAULT;
    case 1008: return NT_NO_TOKEN;
    default: return NT_BAD_ARG;
    }
}

// Unknown classes fail like on a Windows version without them.
NTAPI u32 NtSetInformationProcess(Handle process, u32 class, const void *info, u32 length) {
    (void)process, (void)class;
    return length && !info ? NT_FAULT : NT_BAD_CLASS;
}
NTAPI u32 NtSetInformationThread(Handle thread, u32 class, const void *info, u32 length) {
    enum { THREAD_IMPERSONATION_TOKEN = 5, THREAD_HIDE_FROM_DEBUGGER = 17 };
    if (class == THREAD_HIDE_FROM_DEBUGGER) return length ? NT_SIZE_MISMATCH : 0; // There is no debugger to hide from.
    if (class != THREAD_IMPERSONATION_TOKEN) return length && !info ? NT_FAULT : NT_BAD_CLASS;
    if (length != sizeof(Handle)) return NT_SIZE_MISMATCH;
    if (!info) return NT_FAULT;
    return SetThreadToken(thread == (Handle)-2 ? NULL : &thread, *(const Handle *)info) ? 0 : last_status();
}

// ---- Waits. A negative time is relative, both count units of 100 ns.
static u32 wait_time(const int64_t *time) {
    if (!time) return UINT32_MAX;
    int64_t left = -*time;
    if (*time > 0) {
        int64_t now;
        GetSystemTimeAsFileTime(&now);
        left = *time - now;
    }
    if (left <= 0) return 0;
    uint64_t ms = ((uint64_t)left + 9999) / 10000;
    return ms < UINT32_MAX ? (u32)ms : UINT32_MAX - 1;
}
static u32 wait_status(u32 result) { return result == UINT32_MAX ? last_status() : result; }
NTAPI u32 NtWaitForSingleObject(Handle h, uint8_t alertable, const int64_t *time) {
    return wait_status(WaitForSingleObjectEx(h, wait_time(time), alertable));
}
NTAPI u32 NtWaitForMultipleObjects(u32 count, const Handle *h, u32 any, uint8_t alertable, const int64_t *time) {
    if (!count || count > 64) return 0xc00000efu; // STATUS_INVALID_PARAMETER_1
    if (any > 1) return NT_BAD_ARG;
    return h ? wait_status(WaitForMultipleObjectsEx(count, h, !any, wait_time(time), alertable)) : NT_FAULT;
}
static u32 signal_object(Handle h) {
    if (SetEvent(h)) return 0;
    if (GetLastError() == 5 || ReleaseSemaphore(h, 1, NULL)) return GetLastError() == 5 ? NT_DENIED : 0;
    if (GetLastError() == 298) return 0xc0000047u; // STATUS_SEMAPHORE_LIMIT_EXCEEDED
    if (ReleaseMutex(h)) return 0;
    return GetLastError() == 288 ? 0xc0000046u : NT_BAD_HANDLE; // STATUS_MUTANT_NOT_OWNED
}
NTAPI u32 NtSignalAndWaitForSingleObject(Handle signal, Handle h, uint8_t alertable, const int64_t *time) {
    u32 status = signal_object(signal);
    return status ? status : NtWaitForSingleObject(h, alertable, time);
}
NTAPI u32 SignalObjectAndWait(Handle signal, Handle h, u32 ms, int alertable) {
    u32 status = signal_object(signal);
    if (!status) return WaitForSingleObjectEx(h, ms, alertable);
    SetLastError(status == NT_DENIED ? 5 : status == 0xc0000047u ? 298 : status == 0xc0000046u ? 288 : 6);
    return UINT32_MAX;
}

// ---- Processes, threads and their tokens
static u32 open_object(Handle *out, u32 access, const NtAttributes *a, const ClientId *id, int thread) {
    if (!out || !a) return NT_FAULT;
    if (a->length != sizeof *a || (a->name && id)) return NT_BAD_ARG;
    if (!id) return NT_BAD_ARG;
    int inherit = (a->flags & OBJ_INHERIT) != 0;
    if (thread && id->process && id->process != GetCurrentProcessId()) return NT_UNSUPPORTED;
    Handle h = thread ? OpenThread(access, inherit, (u32)id->thread) : OpenProcess(access, inherit, (u32)id->process);
    if (!h) return GetLastError() == 87 ? NT_BAD_CID : last_status();
    *out = h;
    return 0;
}
NTAPI u32 NtOpenProcess(Handle *out, u32 access, const NtAttributes *a, const ClientId *id) {
    return open_object(out, access, a, id, 0);
}
NTAPI u32 NtOpenThread(Handle *out, u32 access, const NtAttributes *a, const ClientId *id) {
    return open_object(out, access, a, id, 1);
}
NTAPI u32 NtOpenProcessTokenEx(Handle process, u32 access, u32 flags, Handle *out) {
    if (!out) return NT_FAULT;
    if (flags & OBJ_INHERIT) return NT_UNSUPPORTED;
    return OpenProcessToken(process, access, out) ? 0 : last_status();
}
NTAPI u32 NtOpenProcessToken(Handle process, u32 access, Handle *out) {
    return NtOpenProcessTokenEx(process, access, 0, out);
}
NTAPI u32 NtOpenThreadTokenEx(Handle thread, u32 access, uint8_t self, u32 flags, Handle *out) {
    if (!out) return NT_FAULT;
    if (flags & OBJ_INHERIT) return NT_UNSUPPORTED;
    return OpenThreadToken(thread, access, self, out) ? 0 : last_status();
}
NTAPI u32 NtOpenThreadToken(Handle thread, u32 access, uint8_t self, Handle *out) {
    return NtOpenThreadTokenEx(thread, access, self, 0, out);
}

// ---- Suspension
OS u32 WxeSuspend(Handle, u32, void *);
u32 ResumeThread(Handle);
u32 SuspendThread(Handle);
uintptr_t wxe_child_process(uintptr_t, u32, int);
OS int CloseHandle(Handle);
NTAPI u32 NtSuspendThread(Handle thread, u32 *previous) {
    u32 count = SuspendThread(thread);
    if (count == UINT32_MAX) return GetLastError() == 156 ? 0xc000004au : last_status();
    if (previous) *previous = count;
    return 0;
}
NTAPI u32 NtResumeThread(Handle thread, u32 *previous) {
    u32 count = ResumeThread(thread);
    if (count == UINT32_MAX) return last_status();
    if (previous) *previous = count;
    return 0;
}
static u32 process_suspension(Handle process, u32 mode) {
    // Handles from CreateProcess stand for a record of this process.
    Handle own = wxe_child_process(process, 0x0800, 0);
    u32 status = WxeSuspend(own ? own : process, mode, NULL) ? 0 : last_status();
    if (own) CloseHandle(own);
    return status;
}
NTAPI u32 NtSuspendProcess(Handle process) { return process_suspension(process, 1); }
NTAPI u32 NtResumeProcess(Handle process) { return process_suspension(process, 2); }

// ---- Memory
NTAPI u32 NtQueryVirtualMemory(Handle process, const void *at, u32 class, void *out, uintptr_t size, uintptr_t *used) {
    enum { MEMORY_BASIC, BASIC_BYTES = 48 };
    if (class != MEMORY_BASIC) return NT_BAD_CLASS;
    if (size < BASIC_BYTES) return NT_SIZE_MISMATCH;
    if (!out) return NT_FAULT;
    uintptr_t VirtualQueryEx(Handle, const void *, void *, uintptr_t);
    uintptr_t n = VirtualQueryEx(process, at, out, size);
    if (!n) return last_status();
    if (used) *used = n;
    return 0;
}
typedef struct { uintptr_t base, allocation; u32 initial, partition; uintptr_t size; u32 state, protection, type; } MemoryInfo;

// Sections without a name. Those with one live in the namespace of Win32.
NTAPI u32 NtCreateSection(Handle *out, u32 access, const NtAttributes *a, const int64_t *size, u32 protection,
                          u32 attributes, Handle file) {
    enum { SEC_IMAGE = 0x1000000, PAGE_READONLY = 2, PAGE_EXECUTE = 0x10, PAGE_EXECUTE_READ = 0x20 };
    struct { u32 length; void *security; int inherit; } sa = {sizeof sa, NULL, 0};
    (void)access; // The handle has all rights of its owner.
    if (!out) return NT_FAULT;
    if (a) {
        if (a->length != sizeof *a) return NT_BAD_ARG;
        if (a->root || (a->name && a->name->length)) return NT_UNSUPPORTED;
        sa.security = a->security, sa.inherit = (a->flags & OBJ_INHERIT) != 0;
    }
    // The pages of an image have the protection of its sections.
    if (attributes & SEC_IMAGE && (protection == PAGE_EXECUTE || protection == PAGE_EXECUTE_READ))
        protection = PAGE_READONLY;
    uint64_t limit = size ? (uint64_t)*size : 0;
    Handle h = CreateFileMappingW(file ? file : (Handle)-1, &sa, protection | attributes, (u32)(limit >> 32), (u32)limit, NULL);
    if (!h) return GetLastError() == 193 ? 0xc000007bu : last_status(); // STATUS_INVALID_IMAGE_FORMAT
    *out = h;
    return 0;
}
NTAPI u32 NtMapViewOfSection(Handle section, Handle process, void **base, uintptr_t zero_bits, uintptr_t commit,
                             int64_t *offset, uintptr_t *size, u32 inherit, u32 type, u32 protection) {
    enum { MAP_COPY = 1, MAP_WRITE = 2, MAP_READ = 4, GRANULARITY = 65536 };
    (void)commit;
    if (!base || !size) return NT_FAULT;
    if (process != (Handle)-1 || zero_bits || type) return NT_UNSUPPORTED;
    if (inherit != 1 && inherit != 2) return NT_BAD_ARG; // ViewShare, ViewUnmap
    u32 access = protection == 4 ? MAP_WRITE | MAP_READ : protection == 8 ? MAP_COPY :
                 protection == 2 || protection == 0x10 || protection == 0x20 ? MAP_READ : 0;
    if (!access) return 0xc0000045u; // STATUS_INVALID_PAGE_PROTECTION
    uint64_t from = offset ? (uint64_t)*offset : 0;
    if (from % GRANULARITY) return 0xc0000220u; // STATUS_MAPPED_ALIGNMENT
    void *view = MapViewOfFileEx(section, access, (u32)(from >> 32), (u32)from, *size, *base);
    if (!view) return GetLastError() == 487 ? 0xc0000018u : last_status(); // STATUS_CONFLICTING_ADDRESSES
    MemoryInfo info;
    if (VirtualQuery(view, &info, sizeof info)) *size = info.size;
    *base = view;
    return 0;
}
NTAPI u32 NtUnmapViewOfSection(Handle process, void *base) {
    MemoryInfo info;
    if (process != (Handle)-1) return NT_UNSUPPORTED;
    // Any address inside the view names it.
    if (!VirtualQuery(base, &info, sizeof info) || !UnmapViewOfFile((void *)info.allocation)) return 0xc0000019u;
    return 0; // STATUS_NOT_MAPPED_VIEW otherwise
}
NTAPI void *RtlDestroyHeap(void *heap) { return HeapDestroy((Handle)heap) ? NULL : heap; }
// The ring of the last unloaded modules, which crash reporters read from outside.
// The layout is documented; unloads are not recorded, so every entry is empty.
typedef struct {
    void *base;
    uintptr_t size;
    u32 sequence, stamp, checksum;
    u16 name[32];
    u32 version[2];
} UnloadEvent;
_Static_assert(sizeof(UnloadEvent) == 104, "RTL_UNLOAD_EVENT_TRACE");
NTAPI void RtlGetUnloadEventTraceEx(u32 **size, u32 **count, void **trace) {
    enum { EVENTS = 64 };
    static u32 event_size = sizeof(UnloadEvent), event_count = EVENTS;
    static UnloadEvent events[EVENTS];
    static void *first = events;
    *size = &event_size, *count = &event_count, *trace = &first;
}
// No kernel debugger listens. Windows then drops the text, too.
NTAPI u32 DbgPrintEx(u32 component, u32 level, const char *format, ...) {
    (void)component, (void)level, (void)format;
    return 0;
}
NTAPI u32 DbgPrompt(const char *prompt, char *answer, u32 size) {
    (void)prompt;
    if (answer && size) *answer = 0;
    return 0; // characters read
}
NTAPI void DbgBreakPoint(void) { __debugbreak(); }
