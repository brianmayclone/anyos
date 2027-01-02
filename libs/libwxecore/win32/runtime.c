// SPDX-License-Identifier: MIT
// Bootstrap for x86 applications running directly in IA-32e compatibility mode.
#include "dll_directory32.h"
#include "word_wait.h"
#include "runtime.h"
#include "atl_thunk.h"

// In memory_blocks.c
CRT void *memcpy(void *, const void *, size_t);
CRT void *memmove(void *, const void *, size_t);
CRT void *memset(void *, int, size_t);
CRT int memcmp(const void *, const void *, size_t);
CRT void *memchr(const void *, int, size_t);
CRT size_t strlen(const char *);
CRT size_t wcslen(const u16 *);
extern void Wxe32Missing(void);
extern u32 __stdcall MsiDllGetVersion(void *);
// The primary control block immediately precedes the PEB. Worker
// threads have a private TEB but share this block for process data.
static u32 process_block(void) { return DWORD(teb() + 0x30) - 0x1000; }
static u32 image(void) { return DWORD(DWORD(teb() + 0x30) + 8); }

void WIN(SetLastError, 4) SetLastError(u32 e) { DWORD(teb() + 0x34) = e; }
u32 WIN(GetLastError, 0) GetLastError(void) { return DWORD(teb() + 0x34); }
u32 WIN(GetCurrentThreadId, 0) GetCurrentThreadId(void) { return DWORD(teb() + 0x24); }
u32 WIN(GetCurrentProcessId, 0) GetCurrentProcessId(void) { return DWORD(teb() + 0x20); }
u32 WIN(GetCurrentProcess, 0) GetCurrentProcess(void) { return UINT32_MAX; }
u32 WIN(GetCurrentThread, 0) GetCurrentThread(void) { return UINT32_MAX - 1; }
u16 *WIN(GetCommandLineW, 0) GetCommandLineW(void) { return PTR(process_block() + 0x3800); }
// Use kernel32 as the canonical name of the shared PE32 core image.
// Keep the real image base for PE header access and FROM_ADDRESS lookups.
extern const u8 __ImageBase;
static const char kernel32_path[] = "C:\\Windows\\SysWOW64\\kernel32.dll";
static const u32 past_module = 3;
static const char past_path[] = "C:\\Windows\\SysWOW64\\dpnhpast.dll";
static const u32 dwmapi_module = 7;
static const char dwmapi_path[] = "C:\\Windows\\SysWOW64\\dwmapi.dll";
#include "dependency_modules.h"
#include "address_modules.h"
static u32 provider_filename(u32 mod, u16 *out, u32 n) {
    const char *path = kernel32_path;
    u32 size = sizeof kernel32_path;
    const char *dependency = dependency_path(mod);
    if (dependency) path = dependency, size = strlen(path) + 1;
    if (mod == U(&past_module)) path = past_path, size = sizeof past_path;
    if (mod == U(&dwmapi_module)) path = dwmapi_path, size = sizeof dwmapi_path;
    if (mod == U(&kernelbase_module)) path = kernelbase_path, size = sizeof kernelbase_path;
    if (!out || !n) {
        SetLastError(87);
        return 0;
    }
    u32 count = n < size ? n : size;
    for (u32 i = 0; i < count; ++i) {
        out[i] = i + 1 == count ? 0 : path[i];
    }
    if (n < size) {
        SetLastError(122);
        return n;
    }
    return count - 1;
}
u32 __stdcall GetModuleFileNameA(u32, char *, u32);
u32 WIN(GetModuleFileNameW, 12) GetModuleFileNameW(u32 mod, u16 *out, u32 n) {
    if (mod == U(&__ImageBase) || mod == U(&past_module) || mod == U(&dwmapi_module) || mod == U(&kernelbase_module) || dependency_path(mod)) return provider_filename(mod, out, n);
    return wxe_call(0x223, mod, U(out), n, 0);
}
// Win32 keeps its native handle limit. Only DOS used this request to resize it.
u32 WIN(SetHandleCount, 4) SetHandleCount(u32 requested) { return requested; }
u32 WIN(GetStdHandle, 4) GetStdHandle(int id) {
    if (id >= -12 && id <= -10)
        return DWORD(process_block() + 0x2018 + (-10 - id) * 4);
    SetLastError(87);
    return UINT32_MAX;
}
int WIN(SetStdHandle, 8) SetStdHandle(int id, u32 handle) {
    if (id < -12 || id > -10) {
        SetLastError(87);
        return 0;
    }
    DWORD(process_block() + 0x2018 + (-10 - id) * 4) = handle;
    return 1;
}
int WIN(WriteConsoleA, 20) WriteConsoleA(u32 fd, const char *s, u32 n, u32 *written, void *reserved) {
    if (reserved) {
        SetLastError(87);
        return 0;
    }
    return wxe_call(0x212, fd, U(s), n, U(written));
}
// NT I/O services use the 64-bit IO_STATUS_BLOCK even when the caller
// enters through the i386 gate. Synchronous Win32 counts are DWORDs.
// Common statuses emitted by the WXE NT file, memory and wait services.
#include "nt_status.h"
static u32 nt_transfer(u32 service, u32 fd, u32 event, const void *apc, const void *context, u32 *io,
                       const void *buf, u32 len, const int64_t *offset, const u32 *key) {
    if (!io || (!buf && len)) return 0xc000000d;
    if (event || apc || context || key)
        return 0xc00000bb; // No APC completion in this gate.
    uint64_t native[2] = {0};
    u32 status = wxe_call8(service, fd, 0, 0, 0, U(native), U(buf), len, U(offset));
    io[0] = status;
    io[1] = (u32)native[1];
    return status;
}
u32 WIN(NtWriteFile, 36) NtWriteFile(u32 fd, u32 event, void *apc, void *context,
                                     u32 *io, const void *buf, u32 len,
                                     const int64_t *offset, const u32 *key) {
    return nt_transfer(5, fd, event, apc, context, io, buf, len, offset, key);
}
u32 WIN(NtReadFile, 36) NtReadFile(u32 fd, u32 event, void *apc, void *context,
                                   u32 *io, void *buf, u32 len,
                                   const int64_t *offset, const u32 *key) {
    return nt_transfer(4, fd, event, apc, context, io, buf, len, offset, key);
}
int wxe_overlapped(u32, const void *, u32, u32 *, void *, int);
int wxe_pipe_transfer(u32, void *, u32, u32 *, void *, int);
int wxe_run_apcs(void);
static int transfer(u32 service, u32 fd, const void *buf, u32 len, u32 *done, void *overlap) {
    if (done)
        *done = 0;
    if (fd - 0x52000000u < 0x1000000u) { // Kernel objects, like named pipes
        int result = wxe_pipe_transfer(fd, (void *)buf, len, done, overlap, service == 5);
        if (result >= 0) return result;
    }
    if (overlap && (buf || !len))
        return wxe_overlapped(fd, buf, len, done, overlap, service == 5);
    if (!done || (!buf && len)) {
        SetLastError(87);
        return 0;
    }
    uint64_t io[2] = {0};
    u32 status = wxe_call8(service, fd, 0, 0, 0, U(io), U(buf), len, 0);
    if (status && status != 0xc0000011) { // ReadFile succeeds at the end of the file.
        u32 error = RtlNtStatusToDosError(status);
        SetLastError(error == 317 ? 6 : error);
        return 0;
    }
    if (service == 4 && len && !io[1] && wxe_call(0x290, fd, 0, 0, 0) == 3) {
        SetLastError(109);
        return 0;
    }
    *done = (u32)io[1];
    return 1;
}
int WIN(WriteFile, 20) WriteFile(u32 fd, const void *buf, u32 len, u32 *done, void *overlap) {
    return transfer(5, fd, buf, len, done, overlap);
}
int WIN(ReadFile, 20) ReadFile(u32 fd, void *buf, u32 len, u32 *done, void *overlap) {
    return transfer(4, fd, buf, len, done, overlap);
}
int __stdcall SetHandleInformation(u32, u32, u32);
static void print(const char *s) {
    wxe_call(0x2b2, U(s), 0, 0, 0);
}
// The loader records dependency-ordered PE32 DLL callbacks at 0x9200.
// Run them only in user mode. The executable's TLS list stays at 0x9000.
typedef int (__stdcall *DllEntry)(void *, u32, void *);
typedef struct { void *base; Callback tls; DllEntry entry; } DllRecord;
_Static_assert(sizeof(DllRecord) == 12, "PE32 DLL initialization record");
// Keep the kernel startup layout intact. Run-time loads may need several
// callback records per module in the 1024-slot PE32 TLS vector.
enum { STARTUP_RECORDS = (0xa000 - 0x9200) / sizeof(DllRecord), MAX_DLL_RECORDS = 4096 };
static DllRecord extra_records[MAX_DLL_RECORDS - STARTUP_RECORDS];
typedef struct {
    u32 debug;
    int lock, depth;
    u32 owner, sem, spin;
} CS;
void __stdcall EnterCriticalSection(CS *);
void __stdcall LeaveCriticalSection(CS *);
static CS loader_lock = {.lock = -1};
static u8 no_thread_calls[MAX_DLL_RECORDS];
static u32 attached;
static DllRecord *record_at(u32 index) {
    if (index < STARTUP_RECORDS) return PTR(process_block() + 0x9200 + index * sizeof(DllRecord));
    return &extra_records[index - STARTUP_RECORDS];
}
static u32 record_count(void) {
    u32 count = 0;
    while (count < MAX_DLL_RECORDS && __atomic_load_n(&record_at(count)->base, __ATOMIC_ACQUIRE))
        ++count;
    return count;
}
// Components of the running program, in the order they were loaded. A module
// with TLS callbacks has several records. Zero ends the list.
u32 wxe_module_at(u32 index) {
    u32 last = 0;
    for (u32 i = 0, n = record_count(); i < n; ++i) {
        u32 base = U(record_at(i)->base);
        if (base == UINT32_MAX || base == last) continue;
        if (!index--) return base;
        last = base;
    }
    return 0;
}
// References of DLLs that the program loads itself, kept by the kernel.
enum { MODULE_RETAIN, MODULE_PIN, MODULE_RELEASE, MODULE_UNLOAD, MODULE_LAST = 2 };
static u32 module_reference(u32 base, u32 operation) { return wxe_call(0x323, base, operation, 0, 0); }
static int application_module(u32 base) {
    if (!base || base == UINT32_MAX) return 0;
    for (u32 i = 0, n = record_count(); i < n; ++i)
        if (U(record_at(i)->base) == base)
            return 1;
    return 0;
}
int WIN(DisableThreadLibraryCalls, 4) DisableThreadLibraryCalls(u32 base) {
    // The kernel validates module ownership and rejects static TLS. PE32
    // executes its callbacks from the process block, including on workers.
    if (!wxe_call(0x028d, base, 0, 0, 0)) {
        SetLastError(87);
        return 0;
    }
    for (u32 i = 0, n = record_count(); i < n; ++i)
        if (U(record_at(i)->base) == base)
            __atomic_store_n(&no_thread_calls[i], 1, __ATOMIC_RELEASE);
    return 1;
}
// The last argument tells a DLL whether the program itself starts or ends, or
// whether only this DLL comes or goes. Many give nothing back when the program
// ends: the threads that they would wait for are gone by then.
static int dll_notify_locked(u32 reason) {
    int attach = reason == 1 || reason == 2;
    void *whole_process = reason < 2 ? PTR(1) : NULL;
    u32 n = reason == 1 ? record_count() : attached;
    if (!reason)
        attached = 0;
    for (u32 i = 0; i < n; ++i) {
        u32 index = attach ? i : n - 1 - i;
        if (reason >= 2 && __atomic_load_n(&no_thread_calls[index], __ATOMIC_ACQUIRE))
            continue;
        DllRecord *dll = record_at(index);
        if (dll->tls)
            dll->tls(dll->base, reason, whole_process);
        if (dll->entry && !dll->entry(dll->base, reason, whole_process) && reason == 1)
            return 0;
        if (reason == 1 && attached <= i)
            attached = i + 1;
    }
    return 1;
}
static int dll_notify(u32 reason) {
    EnterCriticalSection(&loader_lock);
    int ok = dll_notify_locked(reason);
    LeaveCriticalSection(&loader_lock);
    return ok;
}
void release_children(void);
void wxe_registry_exit(void);
// DLL clients skip waiting for worker threads once the process is ending.
static u8 process_shutdown;
static u32 exiting_thread, exit_status;
// Windows ends every other thread before the DLLs are told that the process
// ends. Here they run until the kernel retires them, so one that asks for its
// thread data after a DLL gave its slot back would see an error that no
// program expects. Such a thread ends here, and whoever waits for it goes on.
static void stop_after_exit(void) {
    u32 leader = __atomic_load_n(&exiting_thread, __ATOMIC_ACQUIRE);
    if (__builtin_expect(leader != 0, 0) && leader != GetCurrentThreadId())
        for (;;) {
            if (teb() != process_block()) wxe_call(2, 0, exit_status, 0, 0);
            Sleep(1000); // the first thread cannot leave alone
        }
}
u8 WIN(RtlDllShutdownInProgress, 0) RtlDllShutdownInProgress(void) {
    return __atomic_load_n(&process_shutdown, __ATOMIC_ACQUIRE);
}
__declspec(noreturn) void WIN(ExitProcess, 4) ExitProcess(u32 code) {
    stop_after_exit();
    u32 nobody = 0;
    __atomic_compare_exchange_n(&exiting_thread, &nobody, GetCurrentThreadId(), 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE);
    stop_after_exit(); // another thread was faster
    exit_status = code;
    __atomic_store_n(&process_shutdown, 1, __ATOMIC_RELEASE);
    dll_notify(0);
    release_children();
    wxe_registry_exit();
    wxe_call(1, 0, code, 0, 0);
    __builtin_trap();
}
__declspec(noreturn) void missing_import(void) {
    u32 index = (U(__builtin_return_address(0)) - U(Wxe32Missing)) / 5 - 1;
    if (index < 4096) {
        u32 slot = process_block() + 0x10000 + index * 8;
        char text[576];
        const char *parts[] = {"WXE32: missing ", PTR(DWORD(slot)), "!",
                               DWORD(slot + 4) ? PTR(DWORD(slot + 4)) : "<ordinal>", "\n"};
        unsigned pos = 0;
        for (unsigned i = 0; i < 5; i++)
            for (const char *s = parts[i]; *s && pos < sizeof text - 1; ++s)
                text[pos++] = *s;
        text[pos] = 0;
        print(text);
    }
    ExitProcess(127);
}
void WIN(OutputDebugStringA, 4) OutputDebugStringA(const char *s) {
    if (s)
        print(s);
}
void WIN(OutputDebugStringW, 4) OutputDebugStringW(const u16 *s) {
    if (s)
        wxe_call(0x2b3, U(s), 0, 0, 0);
}
int WIN(QueryPerformanceCounter, 4) QueryPerformanceCounter(int64_t *t) {
    return t && wxe_call(8, U(t), 0, 0, 0) == 0;
}
int WIN(QueryPerformanceFrequency, 4) QueryPerformanceFrequency(int64_t *f) {
    int64_t now;
    return f && wxe_call(8, U(&now), U(f), 0, 0) == 0;
}
void WIN(GetSystemTimeAsFileTime, 4) GetSystemTimeAsFileTime(int64_t *t) { wxe_call(7, U(t), 0, 0, 0); }
u32 WIN(SleepEx, 8) SleepEx(u32 ms, int alertable) {
    extern u32 wxe_alertable_sleep(u32);
    if (alertable && ms) return wxe_alertable_sleep(ms);
    if (alertable && wxe_run_apcs()) return 0xc0; // WAIT_IO_COMPLETION
    do {
        int64_t interval = -(int64_t)(ms == UINT32_MAX ? 3600000 : ms) * 10000;
        wxe_call(6, 0, U(&interval), 0, 0);
    } while (ms == UINT32_MAX);
    return 0;
}
void WIN(Sleep, 4) Sleep(u32 ms) { SleepEx(ms, 0); }
int WIN(SwitchToThread, 0) SwitchToThread(void) {
    return wxe_call(0x309, 0, 0, 0, 0) == 1;
}
u32 WIN(InterlockedIncrement, 4) InterlockedIncrement(volatile u32 *value) {
    return __atomic_add_fetch(value, 1, __ATOMIC_SEQ_CST);
}
u32 WIN(InterlockedDecrement, 4) InterlockedDecrement(volatile u32 *value) {
    return __atomic_sub_fetch(value, 1, __ATOMIC_SEQ_CST);
}
u32 WIN(InterlockedExchange, 8) InterlockedExchange(volatile u32 *value, u32 next) {
    return __atomic_exchange_n(value, next, __ATOMIC_SEQ_CST);
}
u32 WIN(InterlockedExchangeAdd, 8) InterlockedExchangeAdd(volatile u32 *value, u32 delta) {
    return __atomic_fetch_add(value, delta, __ATOMIC_SEQ_CST);
}
u32 WIN(InterlockedCompareExchange, 12) InterlockedCompareExchange(volatile u32 *value, u32 next, u32 expected) {
    __atomic_compare_exchange_n(value, &expected, next, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST);
    return expected;
}
int WIN(IsDebuggerPresent, 0) IsDebuggerPresent(void) { return *(u8 *)PTR(DWORD(teb() + 0x30) + 2); }
int WIN(IsWow64Process, 8) IsWow64Process(u32 handle, int *out) {
    if (!out) {
        SetLastError(87);
        return 0;
    }
    // The kernel answers 1 for a program with 64 bits and 2 for one with 32.
    const u32 kind = handle == UINT32_MAX ? 2 : wxe_call(0x2dd, handle, 4, 0, 0);
    if (kind) *out = kind == 2;
    return kind != 0;
}
int WIN(IsWow64Process2, 12) IsWow64Process2(uintptr_t process, uint16_t *machine, uint16_t *native) {
    int wow;
    if (!IsWow64Process(process, machine ? &wow : NULL))
        return 0;
    *machine = wow ? 0x014c : 0;
    if (native)
        *native = 0x8664;
    return 1;
}

void *WIN(VirtualAlloc, 16) VirtualAlloc(void *, u32, u32, u32);
int WIN(VirtualFree, 12) VirtualFree(void *, u32, u32);
// Large blocks belong to the heap of the kernel.
static void *raw_alloc(u32 n) { return PTR(wxe_call(0x200, n, 0, 0, 0)); }
static u32 raw_free(void *p) { return wxe_call(0x201, U(p), 0, 0, 0); }
static u32 raw_size(const void *p) { return wxe_call(0x203, U(p), 0, 0, 0); }
static void *raw_next(const void *p) { return PTR(wxe_call(0x327, U(p), 0, 0, 0)); }
#include "heap32.h"
size_t wxe_heap_size(const void *p) { return heap_size(p); }
CRT void *malloc(size_t n) { return heap_alloc(n); }
CRT void free(void *p) { if (p) heap_free(p); }
// Classic i386 MSVCRT exports the scalar and vector C++ allocation
// operators with the cdecl ABI. Pair them with the same process heap.
#pragma comment(linker, "/export:??2@YAPAXI@Z=_wxe_operator_new")
#pragma comment(linker, "/export:??_U@YAPAXI@Z=_wxe_operator_new")
#pragma comment(linker, "/export:??3@YAXPAX@Z=_wxe_operator_delete")
#pragma comment(linker, "/export:??_V@YAXPAX@Z=_wxe_operator_delete")
void *__cdecl wxe_operator_new(size_t n) { return malloc(n ? n : 1); }
void __cdecl wxe_operator_delete(void *p) { if (p) free(p); }

CRT void *calloc(size_t n, size_t width) {
    if (width && n > UINT32_MAX / width)
        return NULL;
    return malloc(n * width);
}
CRT void *realloc(void *p, size_t n) { return heap_realloc(p, n); }
u32 WIN(GetProcessHeap, 0) GetProcessHeap(void) { return DWORD(DWORD(teb() + 0x30) + 0x18); }
#include "private_heap.h"
#include "heap_walk.h"
int WIN(HeapSetInformation, 16) HeapSetInformation(u32 heap, u32 cls, const u32 *info, u32 len) {
    if (heap && heap != GetProcessHeap()) {
        lock_heaps();
        PrivateHeap *h = *find_heap(heap);
        int compatible = h && !h->flags && h->maximum == UINT32_MAX;
        unlock_heaps();
        if (!h || (cls == 0 && !compatible)) {
            SetLastError(h ? 87 : 6);
            return 0;
        }
    }
    if (cls == 0) { // HeapCompatibilityInformation
        // The WXE process heap already pools small allocations by size class.
        if (heap && info && len == sizeof *info && *info == 2)
            return 1;
    } else if (cls == 1 && !info && !len) {
        __atomic_store_n(&heap_strict, 1, __ATOMIC_RELAXED);
        return 1;
    }
    SetLastError(87);
    return 0;
}
#include "heap_lock.h"
static void heap_settle(void) {
    lock_heaps();
    unlock_heaps();
    pool_settle();
}
void *WIN(HeapAlloc, 12) HeapAlloc(u32 heap, u32 flags, u32 n) {
    heap_gate();
    if (flags & ~9u) {
        SetLastError(87);
        return NULL;
    }
    return heap == GetProcessHeap() ? malloc(n) : private_resize(heap, NULL, n, flags);
}
int WIN(HeapFree, 12) HeapFree(u32 heap, u32 flags, void *p) {
    heap_gate();
    if (flags & ~1u) {
        SetLastError(87);
        return 0;
    }
    if (heap != GetProcessHeap()) {
        int freed = private_free(heap, p);
        if (!freed && p) heap_damaged();
        return freed;
    }
    // The free service of the kernel also takes pointers into a small block
    // without freeing it. Require the exact start first.
    if (p && (area_of(p) ? !heap_free(p) : !raw_size(p) || !raw_free(p))) {
        heap_damaged();
        SetLastError(87);
        return 0;
    }
    return 1;
}

__declspec(noreturn) void Wxe32Entry(void) {
    if (!dll_notify(1))
        ExitProcess(0xc0000142u);
    Callback *list = PTR(process_block() + 0x9000);
    for (unsigned i = 0; i < 64 && list[i]; i++)
        list[i](PTR(image()), 1, NULL);
    int(__cdecl * start)(void) = PTR(DWORD(teb() + 0x800));
    ExitProcess(start());
}

void WIN(InitializeSListHead, 4) InitializeSListHead(uint64_t *head) { *head = 0; }
static void startup_info(u32 *out) {
    for (unsigned i = 0; i < 17; i++)
        out[i] = 0;
    out[0] = 68;
    out[11] = 0x100;
    u32 show = wxe_call(0x220, 0, 0, 0, 0);
    if (show) {
        out[11] |= 1;
        out[12] = show & 255;
    }
    for (int i = 0; i < 3; i++)
        out[14 + i] = GetStdHandle(-10 - i);
}
void WIN(GetStartupInfoW, 4) GetStartupInfoW(u32 *out) { startup_info(out); }
void WIN(GetStartupInfoA, 4) GetStartupInfoA(u32 *out) { startup_info(out); }
static u32 cookie;
u32 WIN(EncodePointer, 4) EncodePointer(u32 p) {
    if (!cookie) {
        uint64_t counter = 0;
        wxe_call(8, U(&counter), 0, 0, 0);
        cookie = ((u32)counter ^ image() ^ GetCurrentProcessId()) | 1;
    }
    return p ^ cookie;
}
u32 WIN(DecodePointer, 4) DecodePointer(u32 p) { return EncodePointer(p); }

// One fiber per thread. Allocation and cleanup registrations are
// process-wide, while each TEB has its own values. Epochs invalidate
// stale values after a slot is freed and reallocated on another thread.
typedef void(__stdcall *Cleanup)(void *);
typedef struct {
    u32 epoch;
    Cleanup cleanup;
} Slot;
static Slot fls[128], tls_slots[64];
static u32 storage_lock;
static void lock_slots(void) {
    while (__atomic_exchange_n(&storage_lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void unlock_slots(void) { __atomic_store_n(&storage_lock, 0, __ATOMIC_RELEASE); }
static u32 alloc_slot(Slot *slots, u32 first, u32 limit, Cleanup cb) {
    lock_slots();
    for (u32 i = first; i < limit; i++) {
        if (slots[i].epoch & 1)
            continue;
        slots[i].cleanup = cb;
        slots[i].epoch++;
        unlock_slots();
        return i;
    }
    unlock_slots();
    SetLastError(8);
    return UINT32_MAX;
}
static u32 *slot_value(Slot *slots, u32 i) {
    int fiber = slots == fls;
    if (i >= (fiber ? 128u : 64u) || !(slots[i].epoch & 1)) {
        SetLastError(87);
        return NULL;
    }
    u32 *version = PTR(teb() + (fiber ? 0x400 : 0x900) + 4 * i);
    u32 *value = PTR(teb() + (fiber ? 0x200 : 0xe10) + 4 * i);
    if (*version != slots[i].epoch) {
        *value = 0;
        *version = slots[i].epoch;
    }
    return value;
}
// The exit of the process can begin at any moment. Look after the access, so
// that no thread goes on with what a DLL has given back by then.
static int set_slot(Slot *slots, u32 i, void *v) {
    lock_slots();
    u32 *p = slot_value(slots, i);
    if (p)
        *p = U(v);
    unlock_slots();
    stop_after_exit();
    return p != NULL;
}
static void *get_slot(Slot *slots, u32 i) {
    lock_slots();
    u32 *p = slot_value(slots, i);
    void *result = p ? PTR(*p) : NULL;
    if (p)
        SetLastError(0);
    unlock_slots();
    stop_after_exit();
    return result;
}
static int free_slot(Slot *slots, u32 i) {
    lock_slots();
    u32 *p = slot_value(slots, i);
    if (!p) {
        unlock_slots();
        return 0;
    }
    void *v = PTR(*p);
    *p = 0;
    Cleanup cleanup = slots[i].cleanup;
    slots[i].epoch++;
    unlock_slots();
    if (v && cleanup)
        cleanup(v);
    return 1;
}
u32 WIN(FlsAlloc, 4) FlsAlloc(Cleanup cb) { return alloc_slot(fls, 1, 128, cb); }
int WIN(FlsSetValue, 8) FlsSetValue(u32 index, void *v) { return set_slot(fls, index, v); }
void *WIN(FlsGetValue, 4) FlsGetValue(u32 index) { return get_slot(fls, index); }
// As FlsGetValue, but it never touches the last error.
void *WIN(FlsGetValue2, 4) FlsGetValue2(u32 index) {
    u32 error = GetLastError();
    void *value = get_slot(fls, index);
    SetLastError(error);
    return value;
}
int WIN(FlsFree, 4) FlsFree(u32 index) { return free_slot(fls, index); }
u32 WIN(TlsAlloc, 0) TlsAlloc(void) { return alloc_slot(tls_slots, 0, 64, NULL); }
int WIN(TlsSetValue, 8) TlsSetValue(u32 index, void *v) { return set_slot(tls_slots, index, v); }
void *WIN(TlsGetValue, 4) TlsGetValue(u32 index) { return get_slot(tls_slots, index); }
int WIN(TlsFree, 4) TlsFree(u32 index) { return free_slot(tls_slots, index); }

static void notify_thread(u32 reason) {
    if (reason == 2)
        dll_notify(reason);
    Callback *list = PTR(process_block() + 0x9000);
    for (unsigned i = 0; i < 64 && list[i]; i++)
        list[i](PTR(image()), reason, NULL);
    if (reason == 3)
        dll_notify(reason);
}
__declspec(noreturn) void WIN(ExitThread, 4) ExitThread(u32 status) {
    if (teb() == process_block())
        ExitProcess(status);
    stop_after_exit();
    if (!DWORD(teb() + 0x814)) {
        DWORD(teb() + 0x814) = 1;
        extern void wxe_drop_apcs(void);
        wxe_drop_apcs();
        for (u32 i = 1; i < 128; i++) {
            lock_slots();
            u32 *p = (fls[i].epoch & 1) ? slot_value(fls, i) : NULL;
            void *v = p ? PTR(*p) : NULL;
            Cleanup cb = fls[i].cleanup;
            if (p)
                *p = 0;
            unlock_slots();
            if (cb && v)
                cb(v);
        }
        notify_thread(3);
    }
    extern void release_queue(void);
    release_queue();
    wxe_call(2, 0, status, 0, 0);
    __builtin_trap();
}
typedef u32(__stdcall *ThreadProc)(void *);
static __declspec(noreturn) void worker_entry(void) {
    ThreadProc proc = PTR(DWORD(teb() + 0x800));
    void *arg = PTR(DWORD(teb() + 0x804));
    notify_thread(2);
    ExitThread(proc(arg));
}
u32 WIN(CreateThread, 24)
    CreateThread(const u32 *attrs, u32 stack, ThreadProc proc, void *arg, u32 flags, u32 *tid) {
    if (!proc || (flags & ~0x10004u)) {
        SetLastError(87);
        return 0;
    }
    if (attrs && (attrs[1] || attrs[2])) {
        SetLastError(50);
        return 0;
    }
    return wxe_call8(0x27a, U(worker_entry), stack, U(proc), U(arg), flags, U(tid), 0, 0);
}
u32 WIN(OpenThread, 12) OpenThread(u32 access, int inherit, u32 tid) {
    return wxe_call(0x2c5, access, inherit, tid, 0);
}
int WIN(GetThreadInformation, 16) GetThreadInformation(u32 h, u32 kind, void *data, u32 size) {
    return (int)wxe_call(0x307, h, kind, U(data), size);
}
int WIN(SetThreadInformation, 16) SetThreadInformation(u32 h, u32 kind, const void *data, u32 size) {
    return (int)wxe_call(0x308, h, kind, U(data), size);
}
int WIN(GetThreadPriority, 4) GetThreadPriority(u32 h) {
    return (int)wxe_call(0x27d, h, 0, 0, 0);
}
int WIN(SetThreadPriority, 8) SetThreadPriority(u32 h, int relative) {
    return (int)wxe_call(0x27e, h, relative, 0, 0);
}
int WIN(GetExitCodeThread, 8) GetExitCodeThread(u32 h, u32 *out) {
    if (!out) {
        SetLastError(87);
        return 0;
    }
    if (h == GetCurrentThread()) {
        *out = 259;
        return 1;
    }
    return (int)wxe_call(0x27c, h, U(out), 0, 0);
}

typedef void(__cdecl *Init)(void);
typedef int(__cdecl *Check)(void);
static int app_type, new_mode;
// Old programs write these two directly instead of asking for their address.
CRT int _fmode, _commode;
#define crt_errno (*(int *)PTR(teb() + 0x810))
CRT int *_errno(void) { return &crt_errno; }
// worker_entry already initializes the thread-local CRT state and runs
// detach callbacks on return. The caller retains the join handle.
CRT uintptr_t _beginthreadex(const u32 *attrs, u32 stack, ThreadProc proc, void *arg, u32 flags, u32 *tid) {
    u32 handle = CreateThread(attrs, stack, proc, arg, flags, tid);
    if (!handle)
        crt_errno = GetLastError() == 8 ? 11 : 22;
    return handle;
}
CRT __declspec(noreturn) void _endthreadex(u32 status) { ExitThread(status); }
CRT void _set_app_type(int type) { app_type = type; }
CRT int _query_app_type(void) { return app_type; }
CRT int _set_fmode(int mode) {
    if (mode != 0x4000 && mode != 0x8000 && mode != 0x10000)
        return crt_errno = 22;
    _fmode = mode;
    return 0;
}
CRT int *__p__fmode(void) { return &_fmode; }
CRT int *__p__commode(void) { return &_commode; }
CRT int _set_new_mode(int mode) {
    int previous = new_mode;
    if (mode != 0 && mode != 1) {
        crt_errno = 22;
        return -1;
    }
    new_mode = mode;
    return previous;
}
CRT void _initterm(Init *start, Init *end) {
    for (; start < end; start++)
        if (*start)
            (*start)();
}
CRT int _initterm_e(Check *start, Check *end) {
    for (; start < end; start++)
        if (*start) {
            int status = (*start)();
            if (status)
                return status;
        }
    return 0;
}
CRT __declspec(noreturn) void abort(void) {
    print("WXE32: abort\n");
    ExitProcess(3);
}

int WIN(InitializeCriticalSectionEx, 12) InitializeCriticalSectionEx(CS *c, u32 spin, u32 flags) {
    if (!c || (flags & ~0x01000000u)) {
        SetLastError(87);
        return 0;
    }
    c->debug = 0;
    c->lock = -1;
    c->depth = 0;
    c->owner = c->sem = 0;
    c->spin = spin;
    return 1;
}
void WIN(InitializeCriticalSection, 4) InitializeCriticalSection(CS *c) {
    InitializeCriticalSectionEx(c, 0, 0);
}
int WIN(InitializeCriticalSectionAndSpinCount, 8) InitializeCriticalSectionAndSpinCount(CS *c, u32 spin) {
    return InitializeCriticalSectionEx(c, spin, 0);
}
u32 WIN(SetCriticalSectionSpinCount, 8) SetCriticalSectionSpinCount(CS *c, u32 spin) {
    return __atomic_exchange_n(&c->spin, spin, __ATOMIC_RELAXED);
}
// The semaphore field is the lock itself: 0 is free, 1 taken and 2 taken while
// others may sleep. Only its owner writes the other fields.
static int own_section(CS *c) {
    __atomic_store_n(&c->owner, GetCurrentThreadId(), __ATOMIC_RELAXED);
    c->lock++;
    c->depth++;
    return 1;
}
int WIN(TryEnterCriticalSection, 4) TryEnterCriticalSection(CS *c) {
    u32 expected = 0;
    if (__atomic_load_n(&c->owner, __ATOMIC_RELAXED) != GetCurrentThreadId() &&
        !__atomic_compare_exchange_n(&c->sem, &expected, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
        return 0;
    return own_section(c);
}
void WIN(EnterCriticalSection, 4) EnterCriticalSection(CS *c) {
    if (TryEnterCriticalSection(c)) return;
    u32 spins = __atomic_load_n(&c->spin, __ATOMIC_RELAXED);
    if (spins < 128) spins = 128;
    if (spins > 4096) spins = 4096;
    while (spins--) {
        __asm__ volatile ("pause");
        if (!__atomic_load_n(&c->sem, __ATOMIC_RELAXED) && TryEnterCriticalSection(c))
            return;
    }
    for (u32 waited = 0; __atomic_exchange_n(&c->sem, 2, __ATOMIC_ACQUIRE);) {
        stop_after_exit();
        // Its owner may have stopped for good. Windows ends the process then too.
        int exiting = __atomic_load_n(&exiting_thread, __ATOMIC_ACQUIRE) != 0;
        if (exiting && ++waited > 10) wxe_call(1, 0, exit_status, 0, 0);
        word_wait(&c->sem, 2, exiting ? 20 : UINT32_MAX);
    }
    own_section(c);
}
void WIN(LeaveCriticalSection, 4) LeaveCriticalSection(CS *c) {
    if (__atomic_load_n(&c->owner, __ATOMIC_ACQUIRE) != GetCurrentThreadId()) {
        SetLastError(288);
        return;
    }
    c->lock--;
    if (--c->depth) return;
    __atomic_store_n(&c->owner, 0, __ATOMIC_RELAXED);
    // Only the address is used after this: another thread may free the section.
    if (__atomic_exchange_n(&c->sem, 0, __ATOMIC_SEQ_CST) == 2) word_wake(&c->sem, 1);
}
void WIN(DeleteCriticalSection, 4) DeleteCriticalSection(CS *c) {
    if (c->owner) {
        SetLastError(170);
        return;
    }
    c->debug = c->sem = c->spin = 0;
    c->lock = 0;
}
#include "../crt_exit.h"

// The legacy DLL CRT owns a pair of cursors, without a capacity field.
// It calls and frees these entries itself at module detach.
CRT Init __dllonexit(Init fn, Init **first, Init **last) {
    if (!fn || !first || !last || first == last)
        return NULL;
    EnterCriticalSection(&exit_guard);
    uintptr_t begin = U(*first), end = U(*last);
    Init result = NULL;
    if ((begin || !end) && end >= begin && !((end | begin) % sizeof(Init)) &&
        end - begin <= SIZE_MAX - sizeof(Init)) {
        size_t used = (end - begin) / sizeof(Init);
        Init *table = realloc(*first, (used + 1) * sizeof(Init));
        if (table) {
            table[used] = fn;
            *first = table;
            *last = table + used + 1;
            result = fn;
        }
    }
    LeaveCriticalSection(&exit_guard);
    return result;
}
CRT Init _onexit(Init fn) { return _crt_atexit(fn) == 0 ? fn : NULL; }
// A call of a pure virtual function goes to the handler of the program first.
static Init pure_handler;
CRT Init _set_purecall_handler(Init fn) { return __atomic_exchange_n(&pure_handler, fn, __ATOMIC_ACQ_REL); }
CRT Init _get_purecall_handler(void) { return __atomic_load_n(&pure_handler, __ATOMIC_ACQUIRE); }
CRT __declspec(noreturn) int _purecall(void) {
    Init fn = _get_purecall_handler();
    if (fn) fn();
    abort();
}

// x86 instruction and data caches are coherent. Serialize local instruction
// fetch after writes, without changing page permissions or reading the range.
int WIN(FlushInstructionCache, 12) FlushInstructionCache(u32 process, const void *address, u32 size) {
    if (process != GetCurrentProcess()) {
        SetLastError(6);
        return 0;
    }
    if (address && size && size - 1 > UINT32_MAX - U(address)) {
        SetLastError(87);
        return 0;
    }
    u32 leaf = 0;
    __asm__ volatile("cpuid" : "+a"(leaf) : : "ebx", "ecx", "edx", "memory");
    return 1;
}

int __stdcall IsBadReadPtr(const void *, u32);
int __stdcall IsBadWritePtr(void *, u32);
// The native memory service expects pointer-sized in/out arguments even
// when the caller uses the i386 gate. The previous protection is a DWORD.
int WIN(VirtualProtect, 16) VirtualProtect(void *address, u32 size, u32 protection, u32 *previous) {
    if (!size || !previous || size - 1 > UINT32_MAX - U(address)) {
        SetLastError(87);
        return 0;
    }
    // WXE enforces protection changes on images, views and private memory.
    // Reject other memory instead of reporting a simulated success.
    u32 region[12];
    // VirtualQuery succeeds for MEM_FREE and MEM_RESERVE too.
    if (!wxe_call(0x228, U(address), U(region), sizeof region, 0) ||
        region[8] != 0x1000 || (region[10] != 0x1000000 && region[10] != 0x20000 && region[10] != 0x40000)) {
        SetLastError(487);
        return 0;
    }
    uint64_t base = U(address), length = size;
    u32 status = wxe_call8(11, 0, U(&base), U(&length), protection, U(previous), 0, 0, 0);
    if (!status)
        return 1;
    SetLastError(status == 0xc0000022 ? 5 : status == 0xc000000d || status == 0xc0000045 || status == 0xc000004e ? 87 :
                 status == 0xc0000005 ? 998 : 487);
    return 0;
}

u32 WIN(GetProcessId, 4) GetProcessId(u32);
#include "application_restart.h"

// Memory of other processes can only be read from PE32 programs.
static int own_process(u32 process) {
    const u32 id = process == UINT32_MAX ? 0 : GetProcessId(process);
    if (!id && process != UINT32_MAX) return 0; // ERROR_INVALID_HANDLE
    if (!id || id == GetCurrentProcessId()) return 1;
    SetLastError(5);
    return 0;
}
int WIN(VirtualProtectEx, 20) VirtualProtectEx(u32 process, void *address, u32 size, u32 protection, u32 *previous) {
    return own_process(process) && VirtualProtect(address, size, protection, previous);
}
int WIN(ReadProcessMemory, 20) ReadProcessMemory(u32 process, const void *address, void *out, u32 size, u32 *done) {
    if (done) *done = 0;
    if (process != UINT32_MAX && GetProcessId(process) != GetCurrentProcessId()) {
        // The kernel checks the rights of the handle.
        uint64_t copied = 0;
        const uint64_t args[4] = {U(address), U(out), size, U(&copied)};
        const u32 read = wxe_call(0x31c, process, 0, U(args), 0);
        if (done) *done = (u32)copied;
        return read != 0;
    }
    if (IsBadReadPtr(address, size) || IsBadWritePtr(out, size)) {
        SetLastError(299); // ERROR_PARTIAL_COPY
        return 0;
    }
    __builtin_memmove(out, address, size);
    if (done) *done = size;
    return 1;
}
int WIN(WriteProcessMemory, 20) WriteProcessMemory(u32 process, void *address, const void *in, u32 size, u32 *done) {
    if (done) *done = 0;
    if (!own_process(process)) return 0;
    if (IsBadReadPtr(in, size) || IsBadReadPtr(address, size)) {
        SetLastError(998);
        return 0;
    }
    // Windows lifts the protection of code pages for the copy.
    u32 old = 0;
    int locked = size && IsBadWritePtr(address, size);
    if (locked && !VirtualProtect(address, size, 0x40, &old)) return 0;
    __builtin_memmove(address, in, size);
    if (locked) VirtualProtect(address, size, old, &old);
    FlushInstructionCache(process, address, size);
    if (done) *done = size;
    return 1;
}

int WIN(IsBadReadPtr, 8) IsBadReadPtr(const void *p, u32 bytes) {
    return (bytes && bytes - 1 > ~U(p)) || wxe_call(0x2fc, U(p), bytes, 0, 0);
}
int WIN(IsBadWritePtr, 8) IsBadWritePtr(void *p, u32 bytes) {
    return (bytes && bytes - 1 > ~U(p)) || wxe_call(0x2fd, U(p), bytes, 0, 0);
}

// The WXE gate marshals pointers to 64-bit NT locals, even for i386.
// Pass the current process and let the kernel select a low VMA.
void *WIN(VirtualAlloc, 16) VirtualAlloc(void *address, u32 bytes, u32 kind, u32 protection) {
    uint64_t base = U(address), size = bytes;
    u32 status = wxe_call8(9, 0, U(&base), 0, U(&size), kind, protection, 0, 0);
    if (status) {
        SetLastError(status == 0xc0000017 ? 8 : status == 0xc000000d ? 87 : 487);
        return NULL;
    }
    return PTR(base);
}

int WIN(VirtualFree, 12) VirtualFree(void *address, u32 bytes, u32 kind) {
    uint64_t base = U(address), size = bytes;
    if (wxe_call(10, 0, U(&base), U(&size), kind)) {
        SetLastError(kind == 0x8000 && !bytes ? 487 : 87);
        return 0;
    }
    return 1;
}

u32 WIN(VirtualQuery, 12) VirtualQuery(const void *p, u32 *out, u32 bytes) {
    u32 wide[12];
    if (!out || bytes < 28) {
        SetLastError(87);
        return 0;
    }
    if (!wxe_call(0x228, U(p), U(wide), sizeof wide, 0)) {
        SetLastError(487);
        return 0;
    }
    out[0] = wide[0];
    out[1] = wide[2];
    out[2] = wide[4];
    out[3] = wide[6];
    out[4] = wide[8];
    out[5] = wide[9];
    out[6] = wide[10];
    return 28;
}

// The kernel checks the protection, as for VirtualAlloc. Overlays place code
// near the functions they watch.
void *WIN(VirtualAllocEx, 20) VirtualAllocEx(u32 process, void *address, u32 bytes, u32 kind, u32 protection) {
    return own_process(process) ? VirtualAlloc(address, bytes, kind, protection) : NULL;
}
u32 WIN(VirtualQueryEx, 16) VirtualQueryEx(u32 process, const void *p, u32 *out, u32 bytes) {
    return own_process(process) ? VirtualQuery(p, out, bytes) : 0;
}

// Check the current mapping without fetching or executing guest code.
int WIN(IsBadCodePtr, 4) IsBadCodePtr(const void *p) {
    u32 info[7];
    if (!p || !VirtualQuery(p, info, sizeof info) || info[4] != 0x1000 || (info[5] & 0x100))
        return 1;
    u32 prot = info[5] & 0xff;
    return prot != 0x10 && prot != 0x20 && prot != 0x40 && prot != 0x80;
}

static int equals(const char *a, const char *b) {
    while (*a && *a == *b) {
        ++a;
        ++b;
    }
    return *a == *b;
}
static int starts(const char *a, const char *b) {
    while (*b && *a == *b) ++a, ++b;
    return !*b;
}
// Fold only the two system directories used by 32-bit Windows callers.
// An arbitrary absolute path must never resolve by basename alone.
static unsigned system_prefix(const char *name) {
    static const char *const prefixes[] = {"c:\\windows\\syswow64\\", "c:\\windows\\system32\\"};
    for (unsigned j = 0; j < 2; ++j) {
        const char *prefix = prefixes[j];
        unsigned i = 0;
        while (prefix[i] && (name[i] == prefix[i] || (name[i] == '/' && prefix[i] == '\\')))
            ++i;
        if (!prefix[i])
            return i;
    }
    return 0;
}
// Shared code, distinct ordinal namespaces. OLEAUT32 #12 overlaps SHLWAPI,
// #20 overlaps CABINET, and #8 and #17 overlap MSI and COMCTL32.
static const u32 shlwapi_module = 0;
static const u32 oleaut32_module = 1;
static const u32 msi_module = 2;
static const u32 comctl32_module = 4;
static const u32 ws2_32_module = 5, wsock32_module = 6;
#include "dpnhpast.h"
#include "winsock_ordinals.h"

// Keep the MSI namespace separate from Winsock (notably ordinal 112).
// Mirror the PE32 static import table, resolving by name in wxe32.dll.
static const char *msi_export(u32 ordinal) {
    switch (ordinal) {
    case 7: return "MsiCloseAllHandles";
    case 8: return "MsiCloseHandle";
    case 17: return "MsiCreateRecord";
    case 18: return "MsiDatabaseApplyTransformA";
    case 31: return "MsiDatabaseOpenViewA";
    case 19: return "MsiDatabaseApplyTransformW";
    case 32: return "MsiDatabaseOpenViewW";
    case 33: return "MsiDoActionA";
    case 34: return "MsiDoActionW";
    case 37: return "MsiEnumClientsW";
    case 39: return "MsiEnumComponentQualifiersW";
    case 44: return "MsiEnumProductsA";
    case 45: return "MsiEnumProductsW";
    case 46: return "MsiEvaluateConditionA";
    case 47: return "MsiEvaluateConditionW";
    case 48: return "MsiGetLastErrorRecord";
    case 49: return "MsiGetActiveDatabase";
    case 50: return "MsiGetComponentStateA";
    case 51: return "MsiGetComponentStateW";
    case 53: return "MsiGetFeatureCostA";
    case 57: return "MsiGetFeatureStateA";
    case 61: return "MsiGetFeatureValidStatesA";
    case 63: return "MsiGetLanguage";
    case 64: return "MsiGetMode";
    case 66: return "MsiGetProductCodeW";
    case 67: return "MsiGetProductInfoA";
    case 70: return "MsiGetProductInfoW";
    case 73: return "MsiGetPropertyA";
    case 74: return "MsiGetPropertyW";
    case 75: return "MsiGetSourcePathA";
    case 77: return "MsiGetSummaryInformationA";
    case 79: return "MsiGetTargetPathA";
    case 80: return "MsiGetTargetPathW";
    case 82: return "MsiGetUserInfoW";
    case 87: return "MsiInstallProductA";
    case 88: return "MsiInstallProductW";
    case 89: return "MsiLocateComponentA";
    case 90: return "MsiLocateComponentW";
    case 91: return "MsiOpenDatabaseA";
    case 92: return "MsiOpenDatabaseW";
    case 93: return "MsiOpenPackageA";
    case 94: return "MsiOpenPackageW";
    case 95: return "MsiOpenProductA";
    case 96: return "MsiOpenProductW";
    case 103: return "MsiProcessMessage";
    case 111: return "MsiQueryFeatureStateW";
    case 112: return "MsiQueryProductStateA";
    case 113: return "MsiQueryProductStateW";
    case 114: return "MsiRecordDataSize";
    case 115: return "MsiRecordGetFieldCount";
    case 116: return "MsiRecordGetInteger";
    case 117: return "MsiRecordGetStringA";
    case 118: return "MsiRecordGetStringW";
    case 119: return "MsiRecordIsNull";
    case 120: return "MsiRecordReadStream";
    case 121: return "MsiRecordSetInteger";
    case 122: return "MsiRecordSetStreamA";
    case 124: return "MsiRecordSetStringA";
    case 125: return "MsiRecordSetStringW";
    case 134: return "MsiSetComponentStateA";
    case 136: return "MsiSetExternalUIA";
    case 137: return "MsiSetExternalUIW";
    case 138: return "MsiSetFeatureStateA";
    case 140: return "MsiSetInstallLevel";
    case 141: return "MsiSetInternalUI";
    case 142: return "MsiVerifyDiskSpace";
    case 143: return "MsiSetMode";
    case 144: return "MsiSetPropertyA";
    case 145: return "MsiSetPropertyW";
    case 146: return "MsiSetTargetPathA";
    case 147: return "MsiSetTargetPathW";
    case 148: return "MsiSummaryInfoGetPropertyA";
    case 149: return "MsiSummaryInfoGetPropertyCount";
    case 155: return "MsiUseFeatureW";
    case 158: return "MsiViewClose";
    case 159: return "MsiViewExecute";
    case 160: return "MsiViewFetch";
    case 161: return "MsiViewGetErrorA";
    case 163: return "MsiViewModify";
    case 165: return "MsiDatabaseIsTablePersistentW";
    case 166: return "MsiViewGetColumnInfo";
    case 167: return "MsiRecordClearData";
    case 168: return "MsiEnableLogA";
    case 169: return "MsiEnableLogW";
    case 170: return "MsiFormatRecordA";
    case 171: return "MsiFormatRecordW";
    case 172: return "MsiGetComponentPathA";
    case 173: return "MsiGetComponentPathW";
    case 175: return "MsiApplyPatchW";
    case 179: return "MsiGetPatchInfoW";
    case 189: return "MsiConfigureProductExA";
    case 190: return "MsiConfigureProductExW";
    case 193: return "MsiUseFeatureExW";
    case 195: return "MsiGetFileVersionW";
    case 203: return "MsiProvideQualifiedComponentExW";
    case 204: return "MsiEnumRelatedProductsA";
    case 205: return "MsiEnumRelatedProductsW";
    case 206: return "MsiSetFeatureAttributesA";
    case 209: return "MsiSourceListClearAllW";
    case 232: return "MsiOpenPackageExW";
    case 238: return "MsiRemovePatchesW";
    case 246: return "MsiEnumProductsExW";
    case 248: return "MsiGetProductInfoExW";
    case 256: return "MsiSourceListAddSourceExW";
    case 266: return "MsiSourceListGetInfoW";
    case 281: return "MsiSetExternalUIRecord";
    default: return NULL;
    }
}

static const char *automation_export(u32 ordinal) {
    switch (ordinal) {
#include "oleaut32_ordinals.h" // from oleaut32.def
    case 291: return "LPSAFEARRAY_UserSize";
    case 292: return "LPSAFEARRAY_UserMarshal";
    case 293: return "LPSAFEARRAY_UserUnmarshal";
    case 294: return "LPSAFEARRAY_UserFree";
    default: return NULL;
    }
}

static int xinput(const char *name) {
    return equals(name, "xinput1_1.dll") || equals(name, "xinput1_2.dll") || equals(name, "xinput1_3.dll") ||
           equals(name, "xinput1_4.dll") || equals(name, "xinput9_1_0.dll");
}
static int keyboard_library(const char *name) {
    return equals(name, "kbdus.dll") || equals(name, "kbdgr.dll") || equals(name, "kbdsg.dll") || equals(name, "kbdfr.dll") ||
           equals(name, "kbdpl1.dll") || equals(name, "kbdsp.dll");
}
#include "brought_along.h"
static u32 lookup(const void *raw, int wide, u32 search, int prefer_system) {
    if (!raw)
        return image();
    char name[256];
    u32 i = 0;
    for (; i < sizeof name - 1; i++) {
        unsigned ch = wide ? ((const u16 *)raw)[i] : ((const u8 *)raw)[i];
        if (!ch)
            break;
        if (ch > 127) {
            SetLastError(126);
            return 0;
        }
        name[i] = (char)(ch >= 'A' && ch <= 'Z' ? ch + 32 : ch);
    }
    name[i] = 0;
    unsigned prefix = system_prefix(name);
    if (prefix) {
        // Keep the system search flag, but never fall back to the main image.
        search &= 0x800;
        i -= prefix;
        for (unsigned j = 0; j <= i; ++j)
            name[j] = name[j + prefix];
    }
    u32 app = 0;
    if ((search & 0x200) && !prefer_system) {
        app = wxe_call(wide ? 0x101 : 0x100, U(raw), 0, 0, 0);
        if (app == image() || (app && application_module(app)))
            return app;
    }
    if (i > 0 && i < sizeof(name) - 4) {
        unsigned suffix = 0;
        for (unsigned j = 0; j < i; j++)
            if (name[j] == '.')
                suffix = 1;
        if (!suffix) {
            name[i++] = '.';
            name[i++] = 'd';
            name[i++] = 'l';
            name[i++] = 'l';
            name[i] = 0;
        }
    }
    if (!prefix && (app = own_module(name))) return app;
    if ((search & 0x800) && (app = dependency_module(name))) return app;
    if ((search & 0x800) && unknown_fibers(name)) {
        SetLastError(126);
        return 0;
    }
    // The core API set is provided by the single in-process PE32 runtime.
    if ((search & 0x800) &&
        (equals(name, "kernel32.dll") || equals(name, "kernelbase.dll") || equals(name, "ntdll.dll") ||
         equals(name, "ole32.dll") || equals(name, "oleaut32.dll") || equals(name, "oleacc.dll") ||
         equals(name, "advpack.dll") || equals(name, "setupapi.dll") || equals(name, "netapi32.dll") ||
         equals(name, "activeds.dll") ||
         equals(name, "msi.dll") || equals(name, "cabinet.dll") || equals(name, "wintrust.dll") ||
         equals(name, "bcrypt.dll") || equals(name, "ncrypt.dll") || equals(name, "bcryptprimitives.dll") ||
         equals(name, "msdelta.dll") ||
         equals(name, "rstrtmgr.dll") || equals(name, "wtsapi32.dll") || equals(name, "wer.dll") || equals(name, "msdmo.dll") ||
         equals(name, "mpr.dll") || equals(name, "sensapi.dll") || equals(name, "winscard.dll") || equals(name, "wintypes.dll") ||
         equals(name, "crypt32.dll") || equals(name, "ws2_32.dll") || equals(name, "advapi32.dll") ||
         starts(name, "api-ms-win-core-") || starts(name, "api-ms-win-crt-") ||
         equals(name, "api-ms-win-security-systemfunctions-l1-1-0.dll") ||
         equals(name, "api-ms-win-appmodel-runtime-l1-1-0.dll") ||
         equals(name, "api-ms-win-appmodel-runtime-l1-1-1.dll") ||
         equals(name, "api-ms-win-appmodel-runtime-l1-1-2.dll") ||
         equals(name, "combase.dll") ||
         equals(name, "urlmon.dll") || equals(name, "wininet.dll") ||
         equals(name, "iphlpapi.dll") || equals(name, "webservices.dll") || equals(name, "xmllite.dll") || equals(name, "winhttp.dll") || equals(name, "secur32.dll") || equals(name, "normaliz.dll") ||
         equals(name, "rpcrt4.dll") ||
         equals(name, "imm32.dll") || equals(name, "version.dll") || equals(name, "lz32.dll") || equals(name, "comctl32.dll") ||
         equals(name, "winmm.dll") || equals(name, "winspool.drv") || equals(name, "d3d9.dll") || equals(name, "d3d11.dll") || equals(name, "dwrite.dll") || equals(name, "dwmapi.dll") || equals(name, "msctf.dll") || equals(name, "uxtheme.dll") || equals(name, "windowscodecs.dll") || equals(name, "rasapi32.dll") || equals(name, "uiautomationcore.dll") || equals(name, "ddraw.dll") || equals(name, "dsound.dll") || equals(name, "dinput8.dll") || equals(name, "dxgi.dll") || equals(name, "cfgmgr32.dll") || equals(name, "newdev.dll") || equals(name, "sfc.dll") || equals(name, "propsys.dll") || equals(name, "avifil32.dll") || equals(name, "dpnhpast.dll") ||
         equals(name, "atlthunk.dll") || equals(name, "riched20.dll") || equals(name, "msftedit.dll") || equals(name, "gdiplus.dll") ||
         equals(name, "msimg32.dll") || equals(name, "comdlg32.dll") ||
         equals(name, "shlwapi.dll") || equals(name, "shcore.dll") ||
         equals(name, "api-ms-win-shcore-scaling-l1-1-1.dll") ||
         equals(name, "gdi32.dll") || equals(name, "user32.dll") || equals(name, "shell32.dll") || equals(name, "shfolder.dll") ||
         equals(name, "powrprof.dll") || equals(name, "msacm32.dll") || equals(name, "avrt.dll") || equals(name, "avicap32.dll") || equals(name, "mfplat.dll") || equals(name, "mfreadwrite.dll") || equals(name, "mfplay.dll") || equals(name, "oledlg.dll") || xinput(name) || keyboard_library(name) || equals(name, "pdh.dll") || equals(name, "psapi.dll") || equals(name, "dbghelp.dll") || equals(name, "wsock32.dll") ||
         equals(name, "osppc.dll") || equals(name, "sppc.dll") || equals(name, "slc.dll") || equals(name, "userenv.dll") ||
         equals(name, "ucrtbase.dll") || equals(name, "msvcrt.dll") || equals(name, "wxe32.dll"))) {
        if (equals(name, "dpnhpast.dll")) return U(&past_module);
        if (equals(name, "msi.dll")) return U(&msi_module);
        if (equals(name, "comctl32.dll")) return U(&comctl32_module);
        if (equals(name, "dwmapi.dll")) return U(&dwmapi_module);
        if (equals(name, "kernelbase.dll") || equals(name, "api-ms-win-core-synch-l1-2-0.dll"))
            return U(&kernelbase_module);
        if (equals(name, "oleaut32.dll")) return U(&oleaut32_module);
        if (equals(name, "ws2_32.dll")) return U(&ws2_32_module);
        if (equals(name, "wsock32.dll")) return U(&wsock32_module);
        return equals(name, "shlwapi.dll") ? U(&shlwapi_module) : U(&__ImageBase);
    }
    // A loaded library answers to its name, whatever directories are searched.
    // A path into the system directory names that very file instead.
    if (prefix ? 0 : prefer_system || !(search & 0x200))
        app = wxe_call(wide ? 0x101 : 0x100, U(raw), 0, 0, 0);
    if (app == image() || (app && application_module(app)))
        return app;
    SetLastError(126);
    return 0;
}
u32 WIN(GetModuleHandleA, 4) GetModuleHandleA(const char *s) { return lookup(s, 0, 0xa00, 1); }
u32 WIN(GetModuleHandleW, 4) GetModuleHandleW(const u16 *s) { return lookup(s, 1, 0xa00, 1); }
// Only already mapped modules are eligible. Keep the system and application
// search categories separate when policy narrows
// the set, and prefer the system provider before any application alias.
static u32 directories = 0x1000, image_policy;
int WIN(SetDefaultDllDirectories, 4) SetDefaultDllDirectories(u32 flags) {
    if (!flags || (flags & ~0x1e00u)) {
        SetLastError(87);
        return 0;
    }
    directories = flags;
    return 1;
}
int WIN(SetProcessMitigationPolicy, 12) SetProcessMitigationPolicy(u32 kind, const u32 *policy, u32 bytes) {
    if (!policy || bytes != 4) {
        SetLastError(87);
        return 0;
    }
    // ProcessImageLoadPolicy, PreferSystem32Images. Do not claim support
    // for other protections, signature verification or low-integrity labels.
    if (kind != 10 || (*policy & ~4u)) {
        SetLastError(50);
        return 0;
    }
    if (image_policy & ~*policy) {
        SetLastError(5);
        return 0;
    }
    image_policy |= *policy;
    return 1;
}
int WIN(GetProcessMitigationPolicy, 16)
    GetProcessMitigationPolicy(u32 process, u32 kind, u32 *policy, u32 bytes) {
    if (process != UINT32_MAX || !policy || bytes != 4) {
        SetLastError(87);
        return 0;
    }
    if (kind != 10) {
        SetLastError(50);
        return 0;
    }
    *policy = image_policy;
    return 1;
}
// Use the kernel mapper only for explicit DOS paths. System API aliases
// remain in wxe32.dll. Keep mapped modules pinned like static dependencies.
static u32 map_plugin(const void *s, int wide) {
    if ((wide ? ((const u16 *)s)[0] : ((const u8 *)s)[0]) == 0 ||
        (wide ? ((const u16 *)s)[1] : ((const u8 *)s)[1]) != ':')
        return 0;
    u32 index, base, dependency;
again:
    index = record_count();
    if (index >= MAX_DLL_RECORDS)
        return 0;
    struct {
        uint64_t entry;
        Callback tls[64];
    } init;
    init.entry = 0;
    init.tls[0] = NULL;
    u32 available = MAX_DLL_RECORDS - index;
    base = wxe_call(wide ? 0x104 : 0x103, U(s), 0, available, U(&init));
    // The low bit marks a DLL the plug-in imports. Attach it, then retry.
    dependency = base & 1;
    base &= ~1u;
    if (!base || application_module(base))
        return base;
    // Publish the full callback group before any user callback can trigger
    // a recursive LoadLibrary. The final record always represents DllMain.
    u32 count = 0;
    while (count < 64 && init.tls[count])
        ++count;
    if (count == 64 || count >= available) {
        wxe_call(0x279, base, 0, 0, 0);
        SetLastError(1114);
        return 0;
    }
    for (u32 i = 0; i <= count; ++i) {
        __atomic_store_n(&no_thread_calls[index + i], 0, __ATOMIC_RELAXED);
        DllRecord *record = record_at(index + i);
        record->tls = init.tls[i];
        record->entry = i == count ? PTR((u32)init.entry) : NULL;
        __atomic_store_n(&record->base, PTR(base), __ATOMIC_RELEASE);
    }
    for (u32 i = 0; i < count; ++i)
        init.tls[i](PTR(base), 1, NULL);
    DllEntry entry = record_at(index + count)->entry;
    if (entry && !entry(PTR(base), 1, NULL)) {
        // Keep indices stable if DllMain loaded another plug-in recursively.
        for (u32 i = 0; i <= count; ++i) {
            DllRecord *record = record_at(index + i);
            record->tls = NULL;
            record->entry = NULL;
            __atomic_store_n(&record->base, PTR(UINT32_MAX), __ATOMIC_RELEASE);
        }
        wxe_call(0x279, base, 0, 0, 0);
        SetLastError(1114);
        return 0;
    }
    if (attached <= index + count) attached = index + count + 1;
    if (dependency) goto again;
    return base;
}

// Read-only PE section views never participate in loader registration,
// import resolution, executable mapping, TLS or DllMain callbacks.
u32 wxe_open_datafile(const void *, int, u32);
int wxe_close_datafile(u32);

// Resolve leaf names only against the executable and the system directory.
// Never use the mutable working directory or search PATH.
// Appends a bare library name, with ".dll" if it has no extension.
static int append_name(u16 *path, u32 pos, u32 cap, const void *raw, int wide) {
    u32 start = pos;
    int dot = 0;
    for (u32 i = 0; pos < cap; ++i) {
        u16 ch = wide ? ((const u16 *)raw)[i] : ((const u8 *)raw)[i];
        if (!ch) {
            if (pos == start || path[pos - 1] == '.' || path[pos - 1] == ' ') return 0;
            if (!dot) {
                if (cap - pos < 5) return 0;
                for (const char *s = ".dll"; *s; ++s) path[pos++] = (u16)*s;
            }
            path[pos] = 0;
            return 1;
        }
        if (ch == '/' || ch == '\\' || ch == ':' || (!wide && ch > 127)) return 0;
        if (ch == '.') dot = 1;
        path[pos++] = ch;
    }
    return 0;
}
static u32 map_sibling(const void *raw, int wide, u32 datafile, u32 search) {
    u16 path[512];
    const u32 cap = sizeof path / sizeof *path;
    u16 name[128];
    for (u32 i = 0; i < 128; ++i) {
        name[i] = wide ? ((const u16 *)raw)[i] : ((const u8 *)raw)[i];
        if (name[i] == '/' || name[i] == '\\' || name[i] == ':') break;
        // A side-by-side manifest binds the name before any directory.
        if (!name[i]) {
            if (i && wxe_call(0x31e, U(name), U(path), cap, 0))
                return datafile ? wxe_open_datafile(path, 1, datafile) : map_plugin(path, 1);
            break;
        }
    }
    static const u16 system_folder[] = u"C:\\Windows\\SysWOW64\\";
    enum { SYSTEM = 2 + ADDED_DIRECTORIES };
    for (u32 place = 0; place <= SYSTEM; ++place) {
        u32 pos = 0;
        if (place == 0) {
            if (!(search & 0x200)) continue;
            pos = GetModuleFileNameW(0, path, cap);
            if (pos >= cap) return 0;
            while (pos && path[pos - 1] != '\\') --pos;
        } else if (place < SYSTEM) {
            // SetDllDirectory and AddDllDirectory, for a search without own
            // flags or with USER_DIRS
            if (!(search & 0x400) || !(pos = wxe_dll_directory(place - 1, path, cap))) continue;
        } else {
            if (!(search & 0x800)) break;
            for (; system_folder[pos]; ++pos) path[pos] = system_folder[pos];
        }
        if (!pos) continue; // the program is outside drive C
        if (!append_name(path, pos, cap, raw, wide)) return 0;
        u32 base = datafile ? wxe_open_datafile(path, 1, datafile) : map_plugin(path, 1);
        if (base || GetLastError() == 1114) return base;
    }
    return 0;
}

int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
static int relative_path(const void *s, int wide) {
    for (u32 i = 0;; ++i) {
        u32 ch = wide ? ((const u16 *)s)[i] : ((const u8 *)s)[i];
        if (!ch || ch == ':') return 0;
        if (ch != '/' && ch != '\\') continue;
        u32 next = wide ? ((const u16 *)s)[i + 1] : ((const u8 *)s)[i + 1];
        return i || (next != '/' && next != '\\'); // two in front name a share
    }
}
static u32 load(const void *s, int wide, u32 file, u32 flags) {
    // LOAD_WITH_ALTERED_SEARCH_PATH is mutually exclusive with SEARCH_*.
    // The PE32 mapper receives an explicit path after directory selection.
    // AS_DATAFILE, AS_IMAGE_RESOURCE and AS_DATAFILE_EXCLUSIVE
    u32 datafile = flags & 0x62;
    flags &= ~0x62u;
    if (!s || file || (flags != 8 && (flags & ~0x1f00u))) {
        SetLastError(87);
        return 0;
    }
    // A name with a directory is relative to the current one, not searched for.
    u16 full[260];
    if (relative_path(s, wide)) {
        u16 name[260];
        if (!wide) {
            if (!MultiByteToWideChar(0, 0, s, -1, name, 260)) return 0;
            s = name;
        }
        u32 n = GetFullPathNameW(s, 260, full, NULL);
        if (!n || n >= 260) {
            SetLastError(126); // ERROR_MOD_NOT_FOUND
            return 0;
        }
        s = full;
        wide = 1;
    }
    u32 search = flags == 8 ? 0xa00 : (flags ? flags : directories);
    if (search & 0x1000)
        search |= 0xe00;
    EnterCriticalSection(&loader_lock);
    // Search directories constrain bare names and dependencies. A fully
    // qualified drive path names the requested image directly. The PE32
    // mapper resolves its imports only against the built-in system APIs.
    const u16 *w = s;
    const char *a = s;
    int absolute = wide ? ((w[0] | 32) == 'c' && w[1] == ':' && (w[2] == '\\' || w[2] == '/'))
                        : ((a[0] | 32) == 'c' && a[1] == ':' && (a[2] == '\\' || a[2] == '/'));
    u32 loaded = 0;
    // A file that is only read can be on any drive and beside anything.
    for (u32 i = 0; datafile && !absolute && i < 1024; ++i) {
        const u32 ch = wide ? w[i] : (u8)a[i];
        if (!ch) break;
        absolute = ch == ':' || ch == '/' || ch == '\\';
    }
    // Its path names this very file, even if one of that name is loaded.
    if (datafile && absolute)
        loaded = wxe_open_datafile(s, wide, datafile);
    const u32 failure = GetLastError();
    if (!loaded)
        loaded = lookup(s, wide, search, image_policy & 4);
    if (loaded == U(&__ImageBase) && !datafile && names_brought_along(s, wide)) {
        SetLastError(0); // a search of the system directory alone looks nowhere here
        const u32 own = map_sibling(s, wide, 0, search & ~0x800u); // without the system directory
        if (own || GetLastError() == 1114) loaded = own;
    }
    if (loaded && application_module(loaded)) module_reference(loaded, MODULE_RETAIN);
    if (!loaded && absolute && !datafile)
        loaded = map_plugin(s, wide);
    else if (!loaded)
        loaded = map_sibling(s, wide, datafile, search);
    LeaveCriticalSection(&loader_lock);
    if (!loaded && datafile && absolute)
        SetLastError(failure);
    if (!loaded && (datafile || GetLastError() == 1114))
        return 0;
    if (!loaded) {
        // Only report simple module names. Never print paths or arguments.
        char line[164] = "WXE32: unresolved module ";
        unsigned n = sizeof("WXE32: unresolved module ") - 1;
        for (unsigned i = 0; i < 128; i++) {
            u32 ch = wide ? ((const u16 *)s)[i] : ((const u8 *)s)[i];
            if (!ch) {
                line[n++] = '\n';
                print(line);
                break;
            }
            if ((ch - '0' > 9) && ((ch | 32) - 'a' > 25) && ch != '-' && ch != '.' && ch != '_')
                break;
            line[n++] = ch;
        }
        SetLastError(126);
    }
    return loaded;
}
u32 WIN(LoadLibraryExW, 12) LoadLibraryExW(const u16 *s, u32 file, u32 flags) {
    return load(s, 1, file, flags);
}
u32 WIN(LoadLibraryExA, 12) LoadLibraryExA(const char *s, u32 file, u32 flags) {
    return load(s, 0, file, flags);
}
u32 WIN(LoadLibraryW, 4) LoadLibraryW(const u16 *s) { return load(s, 1, 0, 0); }
u32 WIN(LoadLibraryA, 4) LoadLibraryA(const char *s) { return load(s, 0, 0, 0); }
// Detaches a DLL after its last reference went away and gives up its image.
// Called under the loader lock. Records of other DLLs keep their places.
static void unload_plugin(u32 base) {
    for (u32 i = record_count(); i--;) {
        DllRecord *dll = record_at(i);
        if (U(dll->base) != base) continue;
        if (i < attached) {
            if (dll->tls) dll->tls(dll->base, 0, NULL);
            if (dll->entry) dll->entry(dll->base, 0, NULL);
        }
        dll->tls = NULL;
        dll->entry = NULL;
        __atomic_store_n(&dll->base, PTR(UINT32_MAX), __ATOMIC_RELEASE);
    }
    for (u32 i = record_count(); i && U(record_at(i - 1)->base) == UINT32_MAX; --i) {
        __atomic_store_n(&record_at(i - 1)->base, NULL, __ATOMIC_RELEASE);
        if (attached >= i) attached = i - 1;
    }
    module_reference(base, MODULE_UNLOAD);
}
int WIN(FreeLibrary, 4) FreeLibrary(u32 base) {
    if (base & 3) {
        EnterCriticalSection(&loader_lock);
        int result = wxe_close_datafile(base);
        LeaveCriticalSection(&loader_lock);
        return result;
    }
    if (application_module(base) && base != image()) {
        EnterCriticalSection(&loader_lock);
        u32 state = module_reference(base, MODULE_RELEASE);
        // The process may be ending while its DLLs still free each other.
        if (state == MODULE_LAST && !RtlDllShutdownInProgress()) unload_plugin(base);
        LeaveCriticalSection(&loader_lock);
        if (state) return 1;
    }
    // Implicit dependencies stay loaded for the life of the process.
    if (base == U(&__ImageBase) || base == U(&shlwapi_module) ||
        base == U(&oleaut32_module) || base == U(&msi_module) || base == U(&comctl32_module) || base == U(&past_module) ||
        base == U(&ws2_32_module) || base == U(&wsock32_module) || base == U(&dwmapi_module) || base == U(&kernelbase_module) || dependency_path(base) || application_module(base))
        return 1;
    SetLastError(6);
    return 0;
}
__declspec(noreturn) void WIN(FreeLibraryAndExitThread, 8) FreeLibraryAndExitThread(u32 base, u32 status) {
    FreeLibrary(base);
    ExitThread(status);
}
void *WIN(GetProcAddress, 8) GetProcAddress(u32 base, const char *name) {
    if (dependency_path(base)) return dependency_export(base, name);
    if (base == U(&kernelbase_module)) base = U(&__ImageBase);
    else if (base == U(&__ImageBase) && address_wait(name)) {
        SetLastError(127);
        return NULL;
    }
    if (base == U(&past_module)) {
        if (U(name) == 4 || (U(name) > 65535 && equals(name, "DllGetClassObject"))) return past_get;
        if (U(name) > 65535 && equals(name, "DllCanUnloadNow")) return past_unload;
        SetLastError(127);
        return NULL;
    }
    if (base == U(&msi_module) && U(name) > 65535 && equals(name, "DllGetVersion")) return MsiDllGetVersion;
    const int sockets = base == U(&ws2_32_module) || base == U(&wsock32_module);
    if (sockets || base == U(&oleaut32_module) || base == U(&msi_module)) {
        if (U(name) <= 65535) {
            name = sockets ? socket_export(U(name), base == U(&wsock32_module))
                   : base == U(&msi_module) ? msi_export(U(name)) : automation_export(U(name));
            if (!name) {
                SetLastError(127);
                return NULL;
            }
        }
        base = U(&__ImageBase);
    } else if (base == U(&dwmapi_module)) {
        if (U(name) == 102) name = "DwmEnableComposition"; // import libraries name it by number
        if (U(name) <= 65535) {
            SetLastError(127);
            return NULL;
        }
        base = U(&__ImageBase);
    } else if (base == U(&comctl32_module)) {
        if (U(name) == 17) name = "InitCommonControls";
        else if (U(name) == 344) name = "TaskDialog";
        else if (U(name) == 345) name = "TaskDialogIndirect";
        else if (U(name) == 381) name = "LoadIconWithScaleDown";
        base = U(&__ImageBase);
    } else if (base == U(&shlwapi_module)) {
        // Match the loader's SHLWAPI table, never the core DLL's
        // unrelated exports at the same ordinal (e.g. WSAStartup at 115).
        if (U(name) <= 65535) {
            switch (U(name)) {
            case 12: name = "SHCreateMemStream"; break;
            case 38: name = "CharLowerW"; break;
            case 45: name = "CompareStringW"; break;
            case 52: name = "CreateFileW"; break;
            case 66: name = "FindResourceW"; break;
            case 115: name = "OutputDebugStringW"; break;
            case 150: name = "wvsprintfW"; break;
            case 219: name = "QISearch"; break;
            case 437: name = "IsOS"; break;
            default:
                SetLastError(127);
                return NULL;
            }
        }
        base = U(&__ImageBase);
    }
    if (base != U(&__ImageBase) && base != image() && !application_module(base)) {
        SetLastError(6);
        return NULL;
    }
    if (base == U(&__ImageBase) && U(name) == 680) name = "IsUserAnAdmin"; // the number of SHELL32
    if (base == U(&__ImageBase) && U(name) <= 65535 && U(name) != 2 && U(name) != 4 &&
        !(U(name) >= 6 && U(name) <= 9) && U(name) != 149 && U(name) != 150 && U(name) != 165 && U(name) != 195 &&
        U(name) != 111 && U(name) != 112 && U(name) != 115 &&
        U(name) != 116 && U(name) != 20 && U(name) != 22 && U(name) != 23 &&
        U(name) != 49 && U(name) != 74 && U(name) != 89 && U(name) != 94 && U(name) != 145 &&
        U(name) != 37 && U(name) != 39 && U(name) != 45 && U(name) != 66 && U(name) != 67 &&
        U(name) != 136 && U(name) != 137 &&
        U(name) != 173 && U(name) != 200 && U(name) != 201 && U(name) != 203 &&
        U(name) != 179 && U(name) != 205 && U(name) != 219 && U(name) != 381) {
        char msg[] = "WXE32: unresolved ordinal 00000\n";
        u32 value = U(name);
        for (unsigned i = 0; i < 5; i++) {
            msg[sizeof msg - 3 - i] = '0' + value % 10;
            value /= 10;
        }
        print(msg);
        SetLastError(127);
        return NULL;
    }
    u32 header = base + DWORD(base + 0x3c);
    u32 rva = DWORD(header + 24 + 96), size = DWORD(header + 24 + 100);
    if (rva && size >= 40) {
        u32 *dir = PTR(base + rva);
        u32 *functions = PTR(base + dir[7]), *labels = PTR(base + dir[8]);
        u16 *ordinals = PTR(base + dir[9]);
        u32 idx = UINT32_MAX;
        if (U(name) <= 65535)
            idx = U(name) - dir[4];
        else
            for (u32 i = 0; i < dir[6]; i++)
                if (equals(PTR(base + labels[i]), name)) {
                    idx = ordinals[i];
                    break;
                }
        if (idx < dir[5] && functions[idx] && functions[idx] - rva >= size)
            return PTR(base + functions[idx]);
    }
    // A failed optional lookup is not fatal. Keep it separate from
    // calls through unresolved imports, which cannot safely return.
    if (U(name) > 65535) {
        char msg[160] = "WXE32: unresolved ";
        unsigned pos = sizeof("WXE32: unresolved ") - 1;
        while (*name && pos < sizeof(msg) - 2) {
            unsigned char ch = *name++;
            msg[pos++] = ch >= 33 && ch < 127 ? ch : '?';
        }
        msg[pos++] = '\n';
        msg[pos] = 0;
        print(msg);
    }
    SetLastError(127);
    return NULL;
}

// The loader splits the command line once and constructs both sets of
// null-terminated vectors. Keep the CRT's mutable view separate.
static int argc;
static char **argv, **envp;
static u16 **wargv, **wenvp;
CRT int *__p___argc(void) { return &argc; }
CRT char ***__p___argv(void) { return &argv; }
CRT u16 ***__p___wargv(void) { return &wargv; }
CRT char ***__p__environ(void) { return &envp; }
// The environment that main gets as its third argument.
CRT char ***__p___initenv(void) {
    static char **initial;
    if (!initial) initial = envp;
    return &initial;
}
CRT u16 ***__p__wenviron(void) { return &wenvp; }
static int configure_argv(int mode, int wide) {
    if (!mode)
        return 0;
    if (mode != 1)
        return crt_errno = mode == 2 ? 40 : 22;
    argc = DWORD(process_block() + 0xb000);
    if (wide)
        wargv = PTR(DWORD(process_block() + 0xb008));
    else
        argv = PTR(DWORD(process_block() + 0xb004));
    return 0;
}
CRT int _configure_narrow_argv(int mode) { return configure_argv(mode, 0); }
CRT int _configure_wide_argv(int mode) { return configure_argv(mode, 1); }
CRT char **_get_initial_narrow_environment(void) { return PTR(DWORD(process_block() + 0xb00c)); }
CRT u16 **_get_initial_wide_environment(void) { return PTR(DWORD(process_block() + 0xb010)); }
CRT int _initialize_narrow_environment(void) {
    envp = _get_initial_narrow_environment();
    return 0;
}
CRT int _initialize_wide_environment(void) {
    wenvp = _get_initial_wide_environment();
    return 0;
}
u32 WIN(GetFileType, 4) GetFileType(u32 handle) {
    u32 kind = wxe_call(0x290, handle, 0, 0, 0);
    if (!kind)
        SetLastError(6);
    return kind;
}
static int locale_mode = 2;
CRT int _configthreadlocale(int mode) {
    int old = locale_mode;
    if (mode < 0 || mode > 2) {
        crt_errno = 22;
        return -1;
    }
    if (mode)
        locale_mode = mode;
    return old;
}
typedef int(__cdecl *MathHandler)(void *);
static MathHandler math_handler;
CRT void __setusermatherr(MathHandler handler) { math_handler = handler; }
CRT int _matherr(void *exception) { return math_handler ? math_handler(exception) : 0; }
// WXE already returns I/O errors directly. Keep each process's mode so
// callers can atomically suppress and restore individual dialog flags.
static u32 error_mode;
u32 WIN(GetErrorMode, 0) GetErrorMode(void) {
    return __atomic_load_n(&error_mode, __ATOMIC_SEQ_CST);
}
u32 WIN(SetErrorMode, 4) SetErrorMode(u32 mode) {
    // SEM_NOALIGNMENTFAULTEXCEPT does not apply on x86.
    return __atomic_exchange_n(&error_mode, mode & 0x8003u, __ATOMIC_SEQ_CST);
}
typedef int(__stdcall *Filter)(void *);
static Filter unhandled;
Filter WIN(SetUnhandledExceptionFilter, 4) SetUnhandledExceptionFilter(Filter next) {
    Filter old = unhandled;
    unhandled = next;
    return old;
}
#include "resource_write.h"
int WIN(UnhandledExceptionFilter, 4) UnhandledExceptionFilter(void *info) {
    const u32 *record = PTR(*(const u32 *)info); // code, flags, nested, address, count, parameters
    if (record[4] >= 2 && wxe_make_resource_writable(record[0], record[5], record[6])) return -1;
    return unhandled ? unhandled(info) : 1;
}

// Translate the MS CRT mask to the independent x87 control word and MXCSR.
// _controlfp_s leaves the denormal-operand exception mask alone.
CRT int _controlfp_s(u32 *out, u32 value, u32 mask) {
    static const u32 em[6] = {0x10, 0x80000, 8, 4, 2, 1};
    static const u32 pc[4] = {0x20000, 0x30000, 0x10000, 0};
    u16 cw;
    u32 mx;
    __asm__ volatile("fnstcw %0" : "=m"(cw));
    __asm__ volatile("stmxcsr %0" : "=m"(mx));
    if ((mask & value & ~0x030f031fu) || (mask & value & 0x30000) == 0x30000)
        return crt_errno = 22;
    for (unsigned i = 0; i < 6; i++)
        if (i != 1 && (mask & em[i])) {
            unsigned bit = (value & em[i]) != 0;
            cw = (cw & ~(1u << i)) | (bit << i);
            mx = (mx & ~(128u << i)) | ((bit << 7) << i);
        }
    if (mask & 0x300) {
        cw = (cw & ~0xc00) | ((value & 0x300) << 2);
        mx = (mx & ~0x6000) | ((value & 0x300) << 5);
    }
    if (mask & 0x40000)
        cw = (cw & ~0x1000) | ((value & 0x40000) >> 6);
    if (mask & 0x30000) {
        for (unsigned i = 0; i < 4; i++)
            if ((value & 0x30000) == pc[i])
                cw = (cw & ~0x300) | (i << 8);
    }
    if (mask & 0x3000000) {
        unsigned dn = (value >> 24) & 3;
        mx = (mx & ~0x8040u) | ((dn == 1 || dn == 2) ? 0x8000 : 0) | ((dn == 1 || dn == 3) ? 64 : 0);
    }
    if (mask) {
        __asm__ volatile("fldcw %0" : : "m"(cw));
        __asm__ volatile("ldmxcsr %0" : : "m"(mx));
    }
    if (out) {
        u32 flags = pc[(cw >> 8) & 3] | ((cw >> 2) & 0x300) | ((cw & 0x1000) << 6);
        for (unsigned i = 0; i < 6; i++)
            if (cw & (1 << i))
                flags |= em[i];
        if (((cw ^ (mx >> 7)) & 63) || (((cw >> 10) ^ (mx >> 13)) & 3))
            flags |= 0x80000000u;
        if (mx & 0x8000)
            flags |= (mx & 64) ? 0x1000000 : 0x2000000;
        else if (mx & 64)
            flags |= 0x3000000;
        *out = flags;
    }
    return 0;
}

#define ENV_ALLOC malloc
#define ENV_FREE free
#define ENV_QUERY(dst, request) wxe_call(0x02d9, 0, U(dst), request, 0)
#include "environment.h"
EnvironmentA WIN(GetEnvironmentStrings, 0) GetEnvironmentStrings(void) { return copy_environment(1); }

// This runtime currently supports only the initial thread of a PE32 image.
static int times(u32 handle, u32 expected, uint64_t *created, uint64_t *ended, uint64_t *kernel,
                 uint64_t *user) {
    if (handle != expected) {
        SetLastError(6);
        return 0;
    }
    if (!created || !ended || !kernel || !user) {
        SetLastError(87);
        return 0;
    }
    if (!wxe_call(0x29e, U(kernel), U(user), 0, 0)) {
        SetLastError(998);
        return 0;
    }
    *created = *(uint64_t *)PTR((handle == GetCurrentProcess() ? process_block() : teb()) + 0x808);
    *ended = 0;
    return 1;
}
int WIN(GetThreadTimes, 20) GetThreadTimes(u32 h, uint64_t *c, uint64_t *e, uint64_t *k, uint64_t *u) {
    return times(h, GetCurrentThread(), c, e, k, u);
}
int WIN(GetProcessTimes, 20) GetProcessTimes(u32 h, uint64_t *c, uint64_t *e, uint64_t *k, uint64_t *u) {
    // Validate an opened or duplicated handle before using this process's
    // startup timestamp. The kernel checks identity and query rights.
    if (h != GetCurrentProcess() && !wxe_call(0x2dd, h, 1, 0, 0))
        return 0;
    return times(GetCurrentProcess(), GetCurrentProcess(), c, e, k, u);
}
extern uint64_t __stdcall GetTickCount64(void);
u32 WIN(GetTickCount, 0) GetTickCount(void) { return (u32)GetTickCount64(); }
u32 WIN(timeGetTime, 0) timeGetTime(void) { return GetTickCount(); }

#include "timer_period.h"

static CS locale_lock;
CRT void _lock_locales(void) {
    if (!locale_lock.lock && !locale_lock.depth)
        InitializeCriticalSection(&locale_lock);
    EnterCriticalSection(&locale_lock);
}
CRT void _unlock_locales(void) { LeaveCriticalSection(&locale_lock); }

u16 **WIN(CommandLineToArgvW, 8) CommandLineToArgvW(const u16 *line, int *count) {
    if (!line || !count) {
        SetLastError(87);
        return NULL;
    }
    return PTR(wxe_call(0x233, U(line), U(count), 0, 0));
}
void *WIN(LocalFree, 4) LocalFree(void *p) {
    free(p);
    return NULL;
}
u32 WIN(ExpandEnvironmentStringsW, 12) ExpandEnvironmentStringsW(const u16 *src, u16 *dst, u32 count) {
    return wxe_call(0x224, U(src), U(dst), count, 0);
}

u32 WIN(GetFileAttributesW, 4) GetFileAttributesW(const u16 *name) {
    return wxe_call(0x108, U(name), 0, 0, 0);
}
u32 WIN(GetEnvironmentVariableW, 12) GetEnvironmentVariableW(const u16 *name, u16 *dst, u32 count) {
    return wxe_call(0x221, U(name), U(dst), count, 0);
}

int WIN(MessageBoxW, 16) MessageBoxW(u32 owner, const u16 *text, const u16 *caption, u32 flags) {
    return wxe_call(0x10c, owner, U(text), U(caption), flags);
}
static void system_info(u32 *out, int native) {
    u32 wide[12];
    if (!out || !wxe_call(0x229, U(wide), 0, 0, 0))
        return;
    out[0] = native ? wide[0] : 0;
    out[1] = wide[1];
    out[2] = wide[2];
    out[3] = wide[5] ? 0x7ffeffff : wide[4];
    out[4] = wide[6];
    out[5] = wide[8] > 32 ? 32 : wide[8];
    out[6] = native ? wide[9] : 586;
    out[7] = wide[10];
    out[8] = wide[11];
}
void WIN(GetNativeSystemInfo, 4) GetNativeSystemInfo(u32 *out) { system_info(out, 1); }
void WIN(GetSystemInfo, 4) GetSystemInfo(u32 *out) { system_info(out, 0); }
enum { SYSTEM_32, WINDOWS, SYSTEM_64 };
static u32 system_dir(void *out, u32 cap, int wide, int folder) {
    static const char names[][20] = {"C:\\Windows\\SysWOW64", "C:\\Windows", "C:\\Windows\\System32"};
    const char *name = names[folder];
    u32 size = folder == WINDOWS ? sizeof "C:\\Windows" : sizeof names[0];
    if (cap < size)
        return size;
    if (!out) {
        SetLastError(87);
        return 0;
    }
    for (u32 i = 0; i < size; i++) {
        if (wide)
            ((u16 *)out)[i] = name[i];
        else
            ((char *)out)[i] = name[i];
    }
    return size - 1;
}
// A setup program switches the redirection off and puts the 64-bit files into
// "the system directory".
#define OWN_FOLDER (NATIVE_FOLDER ? SYSTEM_64 : SYSTEM_32)
u32 WIN(GetSystemDirectoryW, 8) GetSystemDirectoryW(u16 *out, u32 cap) { return system_dir(out, cap, 1, OWN_FOLDER); }
u32 WIN(GetSystemDirectoryA, 8) GetSystemDirectoryA(char *out, u32 cap) { return system_dir(out, cap, 0, OWN_FOLDER); }
u32 WIN(GetSystemWow64DirectoryW, 8) GetSystemWow64DirectoryW(u16 *out, u32 cap) { return system_dir(out, cap, 1, SYSTEM_32); }
u32 WIN(GetSystemWow64DirectoryA, 8) GetSystemWow64DirectoryA(char *out, u32 cap) { return system_dir(out, cap, 0, SYSTEM_32); }
// No file here is encrypted, so an existing one is already in plain text.
int WIN(DecryptFileW, 8) DecryptFileW(const u16 *name, u32 reserved) {
    if (reserved) {
        SetLastError(87);
        return 0;
    }
    return GetFileAttributesW(name) != UINT32_MAX;
}

u32 WIN(GetWindowsDirectoryW, 8) GetWindowsDirectoryW(u16 *out, u32 cap) { return system_dir(out, cap, 1, WINDOWS); }
u32 WIN(GetWindowsDirectoryA, 8) GetWindowsDirectoryA(char *out, u32 cap) { return system_dir(out, cap, 0, WINDOWS); }

// MSGBOXPARAMS on x86 has ten DWORD fields. Resource IDs need to be
// resolved in the caller's module before passing text to the UI service.
extern int __stdcall LoadStringW(u32, u32, u16 *, int);
int WIN(MessageBoxIndirectW, 4) MessageBoxIndirectW(const u32 *p) {
    if (!p || p[0] != 40) {
        SetLastError(87);
        return 0;
    }
    const u16 *text = PTR(p[3]), *caption = PTR(p[4]);
    u16 message[1024], title[256];
    if (p[3] && p[3] < 65536) {
        if (!LoadStringW(p[2], p[3], message, 1024)) return 0;
        text = message;
    }
    if (p[4] && p[4] < 65536) {
        if (!LoadStringW(p[2], p[4], title, 256)) return 0;
        caption = title;
    }
    return MessageBoxW(p[1], text, caption, p[5]);
}



int WIN(SetProcessDPIAware, 0) SetProcessDPIAware(void) { return wxe_call(0x141, 0, 0, 0, 0); }
int WIN(SetProcessDpiAwarenessContext, 4) SetProcessDpiAwarenessContext(int context) {
    return wxe_call(0x142, (u32)context, 0, 0, 0);
}
int WIN(IsProcessDPIAware, 0) IsProcessDPIAware(void) { return wxe_call(0x143, 0, 0, 0, 0); }
u32 WIN(GetProcessDpiAwareness, 8) GetProcessDpiAwareness(u32 process, int *awareness) {
    if (!awareness) return 0x80070057u;
    if (process && process != UINT32_MAX && !wxe_call(0x2dd, process, 1, 0, 0))
        return GetLastError() == 5 ? 0x80070005u : 0x80070057u;
    *awareness = IsProcessDPIAware() ? 1 : 0;
    return 0;
}
u32 WIN(GetDpiForSystem, 0) GetDpiForSystem(void) { return wxe_call(0x13e, 0, 0, 0, 0); }
u32 WIN(GetDpiForWindow, 4) GetDpiForWindow(u32 window) { return wxe_call(0x13f, window, 0, 0, 0); }
int WIN(GetThreadDpiAwarenessContext, 0) GetThreadDpiAwarenessContext(void) { return wxe_call(0x169, 0, 0, 0, 0); }
int WIN(SetThreadDpiAwarenessContext, 4) SetThreadDpiAwarenessContext(int context) {
    return wxe_call(0x16a, (u32)context, 0, 0, 0);
}
// Contexts can be inspected even when the per-monitor or GDI-scaled mode
// cannot be selected.
int WIN(GetAwarenessFromDpiAwarenessContext, 4) GetAwarenessFromDpiAwarenessContext(int context) {
    static const signed char awareness[] = {0, 1, 2, 2, 0}; // -1 to -5
    return context <= -1 && context >= -5 ? awareness[-1 - context] : -1;
}
// Valid means supported: only what SetThreadDpiAwarenessContext accepts.
int WIN(IsValidDpiAwarenessContext, 4) IsValidDpiAwarenessContext(int context) {
    return context == -1 || context == -2;
}
int WIN(AreDpiAwarenessContextsEqual, 8) AreDpiAwarenessContextsEqual(int a, int b) {
    return a == b && GetAwarenessFromDpiAwarenessContext(a) != -1;
}
// Same effective double-click interval as libanyui and PE32+.
u32 WIN(GetDoubleClickTime, 0) GetDoubleClickTime(void) { return 400; }
u32 WIN(PowerDeterminePlatformRole, 0) PowerDeterminePlatformRole(void) {
    return wxe_call(0x2e0, 0, 0, 0, 0);
}
u32 WIN(PowerDeterminePlatformRoleEx, 4) PowerDeterminePlatformRoleEx(u32 version) {
    return wxe_call(0x2e1, version, 0, 0, 0);
}
int WIN(GetSystemMetrics, 4) GetSystemMetrics(int index) { return wxe_call(0x11a, index, 0, 0, 0); }
int WIN(GetSystemMetricsForDpi, 8) GetSystemMetricsForDpi(int index, u32 dpi) {
    return wxe_call(0x140, index, dpi, 0, 0);
}
int WIN(SetEnvironmentVariableW, 8) SetEnvironmentVariableW(const u16 *key, const u16 *value) {
    return wxe_call(0x222, U(key), U(value), 0, 0);
}
u32 WIN(GetFullPathNameW, 16) GetFullPathNameW(const u16 *path, u32 cap, u16 *out, u16 **part) {
    // The WXE path service returns a 64-bit address even for a PE32 buffer.
    uint64_t start = 0;
    u32 n = wxe_call(0x293, U(path), cap, U(out), part ? U(&start) : 0);
    if (part && n && n < cap)
        *part = PTR(start);
    if (!n)
        SetLastError(123);
    return n;
}
u32 WIN(GetLongPathNameW, 12) GetLongPathNameW(const u16 *path, u16 *out, u32 cap) {
    u32 n = wxe_call(0x294, U(path), U(out), cap, 0);
    if (!n)
        SetLastError(2);
    return n;
}
u32 WIN(GetCurrentDirectoryW, 8) GetCurrentDirectoryW(u32 cap, u16 *out) {
    return wxe_call(0x225, cap, U(out), 0, 0);
}
int WIN(SetCurrentDirectoryW, 4) SetCurrentDirectoryW(const u16 *path) {
    return wxe_call(0x226, U(path), 0, 0, 0);
}
u32 WIN(GetTempPathW, 8) GetTempPathW(u32 cap, u16 *out) { return wxe_call(0x298, cap, U(out), 0, 0); }

int WIN(LoadStringW, 16) LoadStringW(u32 module, u32 id, u16 *out, int cap) {
    if (!out || cap < 0) {
        SetLastError(87);
        return 0;
    }
    if (cap)
        return wxe_call(0x11f, module, id, U(out), cap);
    uint64_t address = 0;
    int count = wxe_call(0x11f, module, id, U(&address), 0);
    if (address <= UINT32_MAX && address)
        DWORD(U(out)) = (u32)address;
    return count;
}

int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
int WIN(LoadStringA, 16) LoadStringA(u32 module, u32 id, char *out, int cap) {
    if (!out || cap <= 0) {
        SetLastError(87);
        return 0;
    }
    out[0] = 0;
    // RT_STRING entries are length-prefixed and may contain embedded NULs.
    const u16 *text = NULL;
    int units = LoadStringW(module, id, (u16 *)&text, 0);
    if (units <= 0 || !text || cap == 1) return 0;
    int bytes = WideCharToMultiByte(0, 0, text, units, NULL, 0, NULL, NULL);
    if (bytes <= 0) return 0;
    char *buf = bytes < cap ? out : malloc(bytes);
    if (!buf) {
        SetLastError(8);
        return 0;
    }
    int n = WideCharToMultiByte(0, 0, text, units, buf, bytes, NULL, NULL);
    if (buf != out) {
        if (n >= cap) n = cap - 1;
        if (n > 0) __builtin_memcpy(out, buf, n);
        free(buf);
    }
    if (n <= 0) return 0;
    out[n] = 0;
    return n;
}

size_t __stdcall HeapSize(uintptr_t, u32, const void *);
void *WIN(HeapReAlloc, 16) HeapReAlloc(u32 heap, u32 flags, void *p, u32 n) {
    heap_gate();
    if (!p || (flags & ~25u)) {
        SetLastError(87);
        return NULL;
    }
    if (heap != GetProcessHeap())
        return private_resize(heap, p, n, flags);
    u32 old = HeapSize(heap, 0, p);
    if (old == UINT32_MAX)
        return NULL;
    if (flags & 16)
        return n == old ? p : NULL;
    // The reallocator clears what the block gains.
    return realloc(p, n);
}
void *WIN(LocalAlloc, 8) LocalAlloc(u32 flags, u32 n) {
    if (flags & ~0x42u) { // LMEM_MOVEABLE | LMEM_ZEROINIT
        SetLastError(50);
        return NULL;
    }
    return malloc(n);
}

// Local memory is always fixed: the handle is the address and has no lock count.
void *WIN(LocalLock, 4) LocalLock(void *p) {
    if (p && HeapSize(GetProcessHeap(), 0, p) != UINT32_MAX) return p;
    SetLastError(6);
    return NULL;
}
int WIN(LocalUnlock, 4) LocalUnlock(void *p) {
    SetLastError(p && HeapSize(GetProcessHeap(), 0, p) != UINT32_MAX ? 158 : 6); // ERROR_NOT_LOCKED
    return 0;
}

u32 WIN(LocalSize, 4) LocalSize(void *p) {
    u32 bytes = p ? HeapSize(GetProcessHeap(), 0, p) : UINT32_MAX;
    if (bytes != UINT32_MAX) return bytes;
    return SetLastError(6), 0;
}
u32 WIN(LocalFlags, 4) LocalFlags(void *p) {
    if (p && HeapSize(GetProcessHeap(), 0, p) != UINT32_MAX) return 0;
    return SetLastError(6), 0x8000; // LMEM_INVALID_HANDLE
}

// A fixed block only grows with LMEM_MOVEABLE, which may change the pointer.
void *WIN(LocalReAlloc, 12) LocalReAlloc(void *p, u32 n, u32 flags) {
    enum { MOVEABLE = 2, ZEROINIT = 0x40 };
    u32 old = p ? HeapSize(GetProcessHeap(), 0, p) : UINT32_MAX;
    if (old == UINT32_MAX || flags & ~(MOVEABLE | ZEROINIT)) {
        SetLastError(old == UINT32_MAX ? 6 : 50);
        return NULL;
    }
    if (!(flags & MOVEABLE)) {
        if (n <= old) return p;
        SetLastError(8);
        return NULL;
    }
    void *next = realloc(p, n ? n : 1);
    if (!next) SetLastError(8);
    return next;
}

u32 WIN(GetTempPath2W, 8) GetTempPath2W(u32 cap, u16 *out) { return GetTempPathW(cap, out); }
int __stdcall WxeLookupAddress(const char *node, u32 family, u8 *out) {
    return wxe_call(0x2a1, U(node), family, U(out), 0);
}
// The kernel keeps the modes and knows whether a stream is a console: the null
// device is a character device as well. It wants the constants of GetStdHandle.
static u32 console_stream(u32 handle) { return handle > 2 ? handle : (u32)-10 - handle; }
int WIN(SetConsoleMode, 8) SetConsoleMode(u32 handle, u32 mode) {
    return wxe_call(0x215, console_stream(handle), mode, 0, 0);
}
// The native console reads and writes UTF-8, like the Win64 interface.
u32 WIN(GetConsoleCP, 0) GetConsoleCP(void) { return 65001; }
u32 WIN(GetConsoleOutputCP, 0) GetConsoleOutputCP(void) { return 65001; }
int WIN(GetConsoleMode, 8) GetConsoleMode(u32 handle, u32 *mode) {
    if (!mode) {
        SetLastError(87);
        return 0;
    }
    return wxe_call(0x214, console_stream(handle), U(mode), 0, 0);
}
int WIN(WriteConsoleW, 20) WriteConsoleW(u32 handle, const u16 *s, u32 n, u32 *written, void *reserved) {
    if (reserved) {
        SetLastError(87);
        return 0;
    }
    return wxe_call(0x210, handle, U(s), n, U(written));
}

int WIN(ReplaceFileW, 24)
ReplaceFileW(const u16 *dst, const u16 *src, const u16 *backup, u32 flags,
             const void *exclude, const void *reserved) {
    if (exclude || reserved) {
        SetLastError(87);
        return 0;
    }
    return wxe_call(0x29b, U(dst), U(src), U(backup), flags);
}

int __stdcall MoveFileExW(const u16 *, const u16 *, u32); // delayed_move.c
int WIN(MoveFileW, 8) MoveFileW(const u16 *from, const u16 *to) { return MoveFileExW(from, to, 2); }
int WIN(RemoveDirectoryW, 4) RemoveDirectoryW(const u16 *name) { return wxe_call(0x2b4, U(name), 0, 0, 0); }
int WIN(DeleteFileW, 4) DeleteFileW(const u16 *name) { return wxe_call(0x29a, U(name), 0, 0, 0); }
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int WIN(RemoveDirectoryA, 4) RemoveDirectoryA(const char *name) {
    u16 path[1024];
    if (!MultiByteToWideChar(0, 0, name, -1, path, 1024)) return 0;
    return RemoveDirectoryW(path);
}
int WIN(SetCurrentDirectoryA, 4) SetCurrentDirectoryA(const char *name) {
    u16 path[1024];
    if (!MultiByteToWideChar(0, 0, name, -1, path, 1024)) return 0;
    return SetCurrentDirectoryW(path);
}
int WIN(DeleteFileA, 4) DeleteFileA(const char *name) {
    u16 path[1024];
    if (!MultiByteToWideChar(0, 0, name, -1, path, 1024)) return 0;
    return DeleteFileW(path);
}
int WIN(CreateDirectoryW, 8) CreateDirectoryW(const u16 *path, const u32 *attrs) {
    if (attrs && attrs[1]) { // The length is not looked at, as in Windows.
        extern u32 wxe_directory_mode(const void *, u32 *);
        u32 mode;
        u32 error = wxe_directory_mode((const void *)attrs[1], &mode);
        if (error) {
            SetLastError(error);
            return 0;
        }
        return wxe_call(0x2d8, U(path), mode, 0, 0);
    }
    return wxe_call(0x297, U(path), 0, 0, 0);
}
u32 WIN(GetTempFileNameW, 16) GetTempFileNameW(const u16 *dir, const u16 *prefix, u32 id, u16 *out) {
    return wxe_call(0x299, U(dir), U(prefix), id, U(out));
}
static u32 open_file(const u16 *name, u32 access, u32 share, const u32 *attrs,
                     u32 mode, u32 flags, u32 source) {
    // Windows does not look at the length. .NET 8 passes zeros throughout.
    if ((attrs && attrs[1]) || source) {
        SetLastError(50);
        return UINT32_MAX;
    }
    u32 h = wxe_call8(0x106, U(name), access, share, 0, mode, flags, 0, 0);
    if (h != UINT32_MAX && !SetHandleInformation(h, 1, attrs && attrs[2] ? 1 : 0)) {
        wxe_call(3, h, 0, 0, 0);
        return UINT32_MAX;
    }
    return h;
}
u32 WIN(CreateFileW, 28)
    CreateFileW(const u16 *name, u32 access, u32 share, const u32 *attrs, u32 mode, u32 flags, u32 source) {
    return open_file(name, access, share, attrs, mode, flags, source);
}
u32 WIN(OpenFileMappingW, 12) OpenFileMappingW(u32 access, int inherit, const u16 *name) {
    return wxe_call(0x2f8, access, inherit, U(name), 0);
}
u32 WIN(OpenFileMappingA, 12) OpenFileMappingA(u32 access, int inherit, const char *name) {
    return wxe_call(0x2f9, access, inherit, U(name), 0);
}
u32 WIN(CreateFileMappingA, 24)
CreateFileMappingA(u32 h, const u32 *attrs, u32 protect, u32 high, u32 low, const char *name) {
    return wxe_call8(0x2f7, h, U(attrs), protect, high, low, U(name), 0, 0);
}
u32 WIN(CreateFileMappingW, 24)
CreateFileMappingW(u32 h, const u32 *attrs, u32 protect, u32 high, u32 low, const u16 *name) {
    return wxe_call8(0x26d, h, U(attrs), protect, high, low, U(name), 0, 0);
}
void *WIN(MapViewOfFile, 20)
MapViewOfFile(u32 h, u32 access, u32 high, u32 low, u32 bytes) {
    return PTR(wxe_call8(0x26e, h, access, high, low, bytes, 0, 0, 0));
}
int WIN(FlushViewOfFile, 8) FlushViewOfFile(const void *view, u32 bytes) {
    return wxe_call(0x2f5, U(view), bytes, 0, 0);
}
int WIN(UnmapViewOfFile, 4) UnmapViewOfFile(const void *view) {
    return wxe_call(0x26f, U(view), 0, 0, 0);
}
int WIN(GetFileSizeEx, 8) GetFileSizeEx(u32 h, int64_t *size) { return wxe_call(0x109, h, U(size), 0, 0); }
u32 WIN(GetDriveTypeW, 4) GetDriveTypeW(const u16 *root) { return wxe_call(0x2b1, U(root), 1, 0, 0); }
u32 WIN(GetDriveTypeA, 4) GetDriveTypeA(const char *root) { return wxe_call(0x2b1, U(root), 0, 0, 0); }

u32 WIN(GetLogicalDrives, 0) GetLogicalDrives(void) {
    char root[] = "A:\\";
    u32 mask = 0;
    for (unsigned i = 0; i < 26; ++i) {
        root[0] = 'A' + i;
        // DRIVE_UNKNOWN can still be a mapped virtual filesystem.
        if (GetDriveTypeA(root) != 1)
            mask |= 1u << i;
    }
    return mask;
}

#include "drive_strings.h"
u32 WIN(GetLogicalDriveStringsW, 8) GetLogicalDriveStringsW(u32 cap, u16 *out) {
    return drive_strings(cap, out, 1);
}
u32 WIN(GetLogicalDriveStringsA, 8) GetLogicalDriveStringsA(u32 cap, char *out) {
    return drive_strings(cap, out, 0);
}
int WIN(GetDiskFreeSpaceA, 20)
    GetDiskFreeSpaceA(const char *dir, u32 *sectors, u32 *bytes, u32 *free_count, u32 *total) {
    return wxe_call8(0x02d0, U(dir), U(sectors), U(bytes), U(free_count), U(total), 0, 0, 0);
}
int WIN(GetDiskFreeSpaceW, 20)
    GetDiskFreeSpaceW(const u16 *dir, u32 *sectors, u32 *bytes, u32 *free_count, u32 *total) {
    return wxe_call8(0x02d1, U(dir), U(sectors), U(bytes), U(free_count), U(total), 0, 0, 0);
}
int WIN(GetDiskFreeSpaceExW, 16)
    GetDiskFreeSpaceExW(const u16 *dir, uint64_t *available, uint64_t *total, uint64_t *free_bytes) {
    return wxe_call(0x2a9, U(dir), U(available), U(total), U(free_bytes));
}
int WIN(GetDiskFreeSpaceExA, 16)
    GetDiskFreeSpaceExA(const char *dir, uint64_t *available, uint64_t *total, uint64_t *free_bytes) {
    u16 path[1024];
    if (dir && !MultiByteToWideChar(0, 0, dir, -1, path, 1024)) return 0;
    return GetDiskFreeSpaceExW(dir ? path : NULL, available, total, free_bytes);
}
u32 WIN(GetFileSize, 8) GetFileSize(u32 h, u32 *hi) { return wxe_call(0x260, h, U(hi), 0, 0); }
u32 WIN(SetFilePointer, 16) SetFilePointer(u32 h, int offset, int *hi, u32 method) {
    return wxe_call(0x267, h, offset, U(hi), method);
}
int WIN(SetFilePointerEx, 20) SetFilePointerEx(u32 h, int64_t distance, int64_t *out, u32 method) {
    // The PE32 gate passes 32-bit arguments. The legacy seek service
    // combines both halves and updates the file position under one lock.
    int high = (int)((uint64_t)distance >> 32);
    u32 saved = GetLastError();
    SetLastError(0);
    u32 low = SetFilePointer(h, (int)distance, &high, method);
    if (low == UINT32_MAX && GetLastError())
        return 0;
    SetLastError(saved);
    if (out)
        *out = (int64_t)(((uint64_t)(u32)high << 32) | low);
    return 1;
}

int WIN(CloseHandle, 4) CloseHandle(u32);
int wxe_duplicate_token(uintptr_t, uintptr_t, uintptr_t, uintptr_t *, u32, int, u32);
int WxeDispatchDuplicate(uintptr_t, uintptr_t, uintptr_t, uintptr_t *, u32, int, u32);
int WIN(DuplicateHandle, 28) DuplicateHandle(u32 source, u32 object, u32 target, u32 *out,
                                              u32 access, int inherit, u32 flags) {
    // Without a target process, DUPLICATE_CLOSE_SOURCE only closes the handle.
    if (source == UINT32_MAX && !target && (flags & 1)) return CloseHandle(object);
    if ((!out && !(flags & 1)) || (flags & ~3u)) {
        SetLastError(87);
        return 0;
    }
    if (out && object >> 24 == 0x5a && source == UINT32_MAX) // DISPATCH_TOKEN
        return wxe_duplicate_token(source, object, target, (uintptr_t *)out, access, inherit, flags);
    if (out && object >> 24 == 0x51) // DISPATCH_CHILD
        return WxeDispatchDuplicate(source, object, target, (uintptr_t *)out, access, inherit, flags);
    // Native WXE writes a 64-bit handle. PE32 exposes only a DWORD.
    uint64_t value = 0;
    if (!wxe_call8(0x273, source, object, target, U(&value), access, inherit, flags, 0))
        return 0;
    if (out)
        *out = (u32)value;
    return 1;
}

u32 WIN(CoCreateGuid, 4) CoCreateGuid(void *guid) { return wxe_call(0x29d, U(guid), 0, 0, 0); }
void *WIN(CoTaskMemAlloc, 4) CoTaskMemAlloc(u32 n) { return malloc(n ? n : 1); }
void WIN(CoTaskMemFree, 4) CoTaskMemFree(void *p) {
    if (p)
        free(p);
}
// Memory of marshalled interfaces belongs to the task allocator.
void *WIN(NdrOleAllocate, 4) NdrOleAllocate(u32 size) { return CoTaskMemAlloc(size); }
void WIN(NdrOleFree, 4) NdrOleFree(void *p) { CoTaskMemFree(p); }
void *WIN(CoTaskMemRealloc, 8) CoTaskMemRealloc(void *p, u32 n) {
    if (!p)
        return CoTaskMemAlloc(n);
    if (!n) {
        free(p);
        return NULL;
    }
    return realloc(p, n);
}

// On i386 a SLIST_HEADER is one naturally aligned 64-bit CAS word,
// consisting of Next, Depth and a sequence number to distinguish reuse.
u32 *WIN(InterlockedPushEntrySList, 8) InterlockedPushEntrySList(uint64_t *head, u32 *entry) {
    uint64_t old = __atomic_load_n(head, __ATOMIC_ACQUIRE);
    for (;;) {
        *entry = (u32)old;
        uint64_t next = ((old + ((uint64_t)1 << 48)) & 0xffff000000000000ull) |
                        ((old + ((uint64_t)1 << 32)) & 0x0000ffff00000000ull) | U(entry);
        if (__atomic_compare_exchange_n(head, &old, next, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            return PTR(old);
    }
}
u32 *WIN(InterlockedPopEntrySList, 4) InterlockedPopEntrySList(uint64_t *head) {
    uint64_t old = __atomic_load_n(head, __ATOMIC_ACQUIRE);
    while ((u32)old) {
        uint64_t next = (old & 0xffff000000000000ull) |
                        ((old - ((uint64_t)1 << 32)) & 0x0000ffff00000000ull) | DWORD(old);
        if (__atomic_compare_exchange_n(head, &old, next, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            return PTR(old);
    }
    return NULL;
}
u32 *WIN(InterlockedFlushSList, 4) InterlockedFlushSList(uint64_t *head) {
    uint64_t old = __atomic_load_n(head, __ATOMIC_ACQUIRE);
    while ((u32)old) {
        uint64_t next = old & 0xffff000000000000ull;
        if (__atomic_compare_exchange_n(head, &old, next, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            return PTR(old);
    }
    return NULL;
}
u32 *WIN(RtlInterlockedFlushSList, 4) RtlInterlockedFlushSList(uint64_t *head) { return InterlockedFlushSList(head); }
u16 WIN(QueryDepthSList, 4) QueryDepthSList(const uint64_t *head) {
    return (u16)(__atomic_load_n(head, __ATOMIC_ACQUIRE) >> 32);
}

// No kernel debugger is attached that could print or answer.
CRT u32 DbgPrintEx(u32 component, u32 level, const char *format, ...) { return (void)component, (void)level, (void)format, 0; }
u32 WIN(DbgPrompt, 12) DbgPrompt(const char *prompt, char *out, u32 bytes) {
    if (out && bytes) *out = 0;
    return (void)prompt, 0;
}
void WIN(DbgBreakPoint, 0) DbgBreakPoint(void) { __debugbreak(); }

CRT int strncmp(const char *a, const char *b, size_t n) {
    while (n && *a && *a == *b) {
        a++;
        b++;
        n--;
    }
    return n ? (int)(u8)*a - (int)(u8)*b : 0;
}
// PE32 UCRT uses unsigned byte comparisons and UTF-16 code units.
CRT int strcmp(const char *a, const char *b) {
    return strncmp(a, b, SIZE_MAX);
}
CRT int wcscmp(const u16 *a, const u16 *b) {
    while (*a && *a == *b) {
        ++a;
        ++b;
    }
    return (int)*a - *b;
}
CRT char *strcpy(char *out, const char *s) {
    return memcpy(out, s, strlen(s) + 1);
}
CRT char *strncpy(char *out, const char *s, size_t count) {
    size_t i = 0;
    for (; i < count && s[i]; ++i) out[i] = s[i];
    for (; i < count; ++i) out[i] = 0;
    return out;
}
CRT u16 *wcscpy(u16 *out, const u16 *s) {
    return memcpy(out, s, (wcslen(s) + 1) * sizeof(u16));
}
CRT char *strcat(char *out, const char *s) {
    strcpy(out + strlen(out), s);
    return out;
}
CRT u16 *wcscat(u16 *out, const u16 *s) {
    wcscpy(out + wcslen(out), s);
    return out;
}
CRT char *_strdup(const char *s) {
    if (!s) return NULL;
    size_t n = strlen(s) + 1;
    char *copy = malloc(n);
    if (!copy) {
        *_errno() = 12;
        return NULL;
    }
    return memcpy(copy, s, n);
}
CRT char *strchr(const char *s, int c) {
    do {
        if ((u8)*s == (u8)c) return (char *)s;
    } while (*s++);
    return NULL;
}
CRT char *strrchr(const char *s, int c) {
    char *last = NULL;
    do {
        if ((u8)*s == (u8)c) last = (char *)s;
    } while (*s++);
    return last;
}
CRT u16 *wcschr(const u16 *s, u16 c) {
    do {
        if (*s == c) return (u16 *)s;
    } while (*s++);
    return NULL;
}
CRT char *strstr(const char *s, const char *needle) {
    if (!*needle) return (char *)s;
    size_t n = strlen(needle);
    for (; *s; ++s)
        if (*s == *needle && !strncmp(s, needle, n)) return (char *)s;
    return NULL;
}

CRT u16 *_wcsdup(const u16 *s) {
    if (!s)
        return NULL;
    unsigned n = 0;
    while (s[n])
        n++;
    u16 *copy = malloc((n + 1) * 2);
    if (copy)
        memcpy(copy, s, (n + 1) * 2);
    return copy;
}

// Keep the process subset distinct from the online processor mask.
int WIN(GetProcessAffinityMask, 12) GetProcessAffinityMask(u32 process, u32 *allowed, u32 *active) {
    if (process != UINT32_MAX || !allowed || !active) {
        SetLastError(process != UINT32_MAX ? 6 : 87);
        return 0;
    }
    u32 info[9] = {0};
    system_info(info, 0);
    if (!info[4]) {
        SetLastError(31);
        return 0;
    }
    u32 mask = wxe_call(0x2ef, 0, 0, 0, 0);
    if (!mask || (mask & ~info[4])) {
        SetLastError(31);
        return 0;
    }
    *allowed = mask;
    *active = info[4];
    return 1;
}

#include "../processor_caches.h"
// Mirror WXE's single virtual package and node on i386. The processor
// mask is a DWORD here, so the union starts at byte 8 rather than 16.
typedef struct {
    u32 mask, relation;
    uint64_t data[2];
} ProcessorRecord32;
_Static_assert(sizeof(ProcessorRecord32) == 24, "SYSTEM_LOGICAL_PROCESSOR_INFORMATION PE32");

int WIN(GetLogicalProcessorInformation, 8)
GetLogicalProcessorInformation(ProcessorRecord32 *out, u32 *length) {
    if (!length) {
        SetLastError(87);
        return 0;
    }
    u32 info[9] = {0};
    system_info(info, 0);
    if (!info[4] || !info[5] || info[5] > 32) {
        SetLastError(31);
        return 0;
    }
    ProcessorCache caches[CACHE_LIMIT];
    const u32 kinds = processor_caches(caches);
    u32 capacity = *length;
    *length = (info[5] + 2 + cache_rows(caches, kinds, info[5])) * sizeof(*out);
    if (capacity < *length || !out) {
        SetLastError(capacity < *length ? 122 : 87);
        return 0;
    }
    for (u32 bits = info[4]; bits; bits &= bits - 1)
        *out++ = (ProcessorRecord32){.mask = bits & -bits};
    *out++ = (ProcessorRecord32){.mask = info[4], .relation = 1};
    *out++ = (ProcessorRecord32){.mask = info[4], .relation = 3};
    for (u32 i = 0; i < kinds; ++i)
        for (uintptr_t rest = info[4]; rest;) {
            const CacheDescriptor *is = &caches[i].is;
            *out++ = (ProcessorRecord32){.mask = next_processors(&rest, cache_width(caches + i, info[5])), .relation = 2,
                                         .data = {is->level | is->ways << 8 | (u32)is->line << 16 | (uint64_t)is->size << 32, is->kind}};
        }
    return 1;
}

#include "process_names32.h"

static int module_ex(u32 flags, const void *name, u32 *module, int wide) {
    if (!module || (flags & ~7u) || (flags & 3u) == 3u) {
        SetLastError(87);
        return 0;
    }
    *module = 0;
    if (flags & 4) {
        u32 region[7];
        if (!VirtualQuery(name, region, sizeof region) || region[6] != 0x1000000) {
            SetLastError(126);
            return 0;
        }
        *module = region[1];
    } else
        *module = lookup(name, wide, 0xa00, 1);
    // The executable and the built-in system runtime are always pinned.
    if (application_module(*module) && !(flags & 2)) module_reference(*module, flags & 1 ? MODULE_PIN : MODULE_RETAIN);
    return *module != 0;
}
int WIN(GetModuleHandleExW, 12) GetModuleHandleExW(u32 flags, const u16 *name, u32 *module) {
    return module_ex(flags, name, module, 1);
}
int WIN(GetModuleHandleExA, 12) GetModuleHandleExA(u32 flags, const char *name, u32 *module) {
    return module_ex(flags, name, module, 0);
}
CRT __declspec(noreturn) void terminate(void) { abort(); }

#include "shlwapi_urls.h"
#include "url_parts.h"
