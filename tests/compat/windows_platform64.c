// SPDX-License-Identifier: MIT
// PE32+ system functions that browsers and Office look up at run time, and
// images that several processes share. Exit code 0 is success.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
API H LoadLibraryA(const char *);
API int FreeLibrary(H);
API void *GetProcAddress(H, const char *);
API U GetLastError(void);
API H GetCurrentProcess(void);
API int VirtualProtect(void *, uintptr_t, U, U *);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API int CloseHandle(H);
API U GetModuleFileNameW(H, W *, U);
API const W *GetCommandLineW(void);
API __declspec(noreturn) void ExitProcess(U);
#define CHECK(code, test) do { if (!(test)) ExitProcess(code); } while (0)
#define GET(name, dll) name = GetProcAddress(LoadLibraryA(dll), #name); CHECK(1, name)

typedef struct {
    uint8_t set[16];
    U size, id, name_offset, name_bytes;
} Instance;

static void counters(void) {
    U (*PerfStartProviderEx)(const void *, const void *, void **);
    U (*PerfStopProvider)(void *);
    U (*PerfSetCounterSetInfo)(void *, const void *, U);
    Instance *(*PerfCreateInstance)(void *, const void *, const W *, U);
    U (*PerfDeleteInstance)(void *, Instance *);
    U (*PerfSetCounterRefValue)(void *, Instance *, U, void *);
    GET(PerfStartProviderEx, "advapi32.dll");
    GET(PerfStopProvider, "advapi32.dll");
    GET(PerfSetCounterSetInfo, "advapi32.dll");
    GET(PerfCreateInstance, "advapi32.dll");
    GET(PerfDeleteInstance, "advapi32.dll");
    GET(PerfSetCounterRefValue, "advapi32.dll");
    static const uint8_t provider_id[16] = {1}, other[16] = {3};
    static struct {
        uint8_t set[16], provider[16];
        U counters, kind;
        uint8_t info[32];
    } set = {{2}, {1}, 1, 0, {0}};
    _Static_assert(sizeof set == 72, "counter set");
    void *provider = 0;
    uint64_t value = 0;
    CHECK(10, PerfStartProviderEx(0, 0, &provider) == 87);
    CHECK(11, !PerfStartProviderEx(provider_id, 0, &provider) && provider);
    CHECK(12, PerfSetCounterSetInfo(provider, &set, 40) == 87);
    CHECK(13, !PerfSetCounterSetInfo(provider, &set, sizeof set));
    CHECK(14, PerfSetCounterSetInfo(provider, &set, sizeof set) == 183);
    CHECK(15, !PerfCreateInstance(provider, other, L"x", 7));
    Instance *one = PerfCreateInstance(provider, set.set, L"one", 7);
    CHECK(16, one && one->id == 7 && one->set[0] == 2 && one->name_bytes == 8 && one->name_offset >= 40 &&
              ((W *)((char *)one + one->name_offset))[2] == 'e');
    CHECK(17, !PerfSetCounterRefValue(provider, one, 1, &value) && PerfSetCounterRefValue(provider, one, 1, 0) == 87);
    CHECK(18, !PerfDeleteInstance(provider, one) && !PerfStopProvider(provider));
}

static void queries(void) {
    U (*GetActiveProcessorCount)(W);
    U (*GetCurrentProcessorNumber)(void);
    int (*PrefetchVirtualMemory)(H, uintptr_t, void *, U);
    U (*ImmGetIMEFileNameW)(H, W *, U);
    U (*accept)(W *, U *) = GetProcAddress(LoadLibraryA("shlwapi.dll"), (const char *)14);
    void (*ReleaseStgMedium)(void *);
    void *(*GlobalAlloc)(U, uintptr_t);
    GET(GetActiveProcessorCount, "kernel32.dll");
    GET(GetCurrentProcessorNumber, "kernel32.dll");
    GET(PrefetchVirtualMemory, "kernel32.dll");
    GET(ImmGetIMEFileNameW, "imm32.dll");
    GET(ReleaseStgMedium, "ole32.dll");
    GET(GlobalAlloc, "kernel32.dll");
    U count = GetActiveProcessorCount(0xffff);
    CHECK(20, count && count == GetActiveProcessorCount(0) && !GetActiveProcessorCount(1) && GetLastError() == 87);
    CHECK(21, GetCurrentProcessorNumber() < 256);
    struct { void *address; uintptr_t bytes; } range = {&count, 4};
    CHECK(22, PrefetchVirtualMemory(GetCurrentProcess(), 1, &range, 0) &&
              !PrefetchVirtualMemory(GetCurrentProcess(), 0, &range, 0) && GetLastError() == 87);
    W text[64] = {'x'};
    CHECK(23, !ImmGetIMEFileNameW(0x4070407, text, 64) && !text[0]);
    U units = 64;
    CHECK(24, accept && !accept(text, &units) && units >= 2 && !text[units]);
    units = 1;
    CHECK(25, accept(text, &units) == 0x8007007a);
    struct { U kind; void *data, *owner; } medium = {1, GlobalAlloc(2, 16), 0};
    CHECK(26, medium.data);
    ReleaseStgMedium(&medium);
    CHECK(27, !medium.kind && !medium.data);
}

// Pages of a library are shared until one process changes its own copy.
static uint8_t *code(void) { return GetProcAddress(LoadLibraryA("shlwapi.dll"), "IUnknown_GetWindow"); }
static int patch(uint8_t *p, uint8_t with) {
    U old, again;
    if (!VirtualProtect(p, 1, 0x40, &old) || (old != 0x20 && old != 0x80)) return 0;
    *p = with;
    return *p == with && VirtualProtect(p, 1, old, &again) && *p == with;
}
static void sharing(void) {
    static W path[260], line[] = L"platform64.exe #child";
    static H startup[13] = {104};
    H info[3];
    U status;
    uint8_t *p = code();
    CHECK(30, p);
    uint8_t original = *p;
    CHECK(31, original != 0xcc && patch(p, 0xcc));
    CHECK(32, GetModuleFileNameW(0, path, 260) &&
              CreateProcessW(path, line, 0, 0, 0, 0, 0, 0, startup, info));
    CHECK(33, !WaitForSingleObject(info[0], 20000) && GetExitCodeProcess(info[0], &status));
    CHECK(34, status == original); // The child saw the file's byte.
    CHECK(35, *p == 0xcc && patch(p, original)); // Its change is not visible here.
    CHECK(36, CloseHandle(info[0]) && CloseHandle(info[1]));
}

void mainCRTStartup(void) {
    for (const W *p = GetCommandLineW(); *p; ++p)
        if (*p == '#') {
            uint8_t *byte = code(), value = byte ? *byte : 0;
            ExitProcess(byte && patch(byte, 0x90) ? value : 0xcc);
        }
    counters();
    queries();
    sharing();
    ExitProcess(0);
}
