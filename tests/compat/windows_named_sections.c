// SPDX-License-Identifier: MIT
// Both processes use the name, never a shared handle value.
#include <stddef.h>
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API H CreateFileMappingW(H, void *, U, U, U, const W *);
API H CreateEventA(void *, int, int, const char *);
API H CreateFileMappingA(H, void *, U, U, U, const char *);
API H OpenFileMappingA(U, int, const char *);
API H OpenFileMappingW(U, int, const W *);
API volatile U *MapViewOfFile(H, U, U, U, size_t);
API int UnmapViewOfFile(const volatile void *);
typedef struct { H base, allocation; U initial; H size; U state, protection, kind; } Info;
API H VirtualQuery(const volatile void *, Info *, H);
API volatile U *VirtualAlloc(volatile void *, H, U, U);
API volatile U *VirtualAllocEx(H, volatile void *, H, U, U);
API int VirtualFree(volatile void *, H, U);
API U GetLastError(void);
API H CreateEventW(void *, int, int, const W *);
API H OpenEventW(U, int, const W *);
API int CloseHandle(H);
API const W *GetCommandLineW(void);
API U GetModuleFileNameW(H, W *, U);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API __declspec(noreturn) void ExitProcess(U);

static const W name[] = L"Local\\WxeNamedSectionProbe";
static const char alias[] = "WxeNamedSectionProbe";

static const char reserve_name[] = "WxeSharedReserveProbe";
static volatile U *reserved_view(void) {
    if (CreateFileMappingA(~(H)0, NULL, 0x0c000004, 0, 131072, reserve_name) || GetLastError() != 87)
        ExitProcess(30);
    H h = CreateFileMappingA(~(H)0, NULL, 0x04000004, 0, 131072, reserve_name);
    volatile U *ro = MapViewOfFile(h, 4, 0, 65536, 0);
    volatile U *rw = MapViewOfFile(h, 2, 0, 0, 0);
    Info info;
    if (!h || !ro || !rw || !CloseHandle(h) ||
        VirtualQuery(ro, &info, sizeof info) != sizeof info || info.kind != 0x40000 ||
        info.state != 0x2000 || info.size != 65536 || info.protection || info.initial != 2)
        ExitProcess(31);
    if (VirtualAlloc(ro, 4096, 0x1000, 4) || VirtualFree(ro, 0, 0x8000) ||
        VirtualAlloc(rw + 16384, 4096, 0x1000, 4) != rw + 16384 ||
        VirtualQuery(ro, &info, sizeof info) != sizeof info || info.size != 4096 ||
        info.state != 0x1000 || info.protection != 2 || *ro || rw[16384]) ExitProcess(32);
    rw[16384] = 77;
    if (*ro != 77 || VirtualAlloc(rw + 16384, 8192, 0x1000, 4) != rw + 16384 ||
        *ro != 77 || ro[1024] || !UnmapViewOfFile(rw)) ExitProcess(33);
    return ro;
}

static void child(void) {
    H shared = OpenFileMappingA(2, 0, reserve_name);
    volatile U *page = MapViewOfFile(shared, 2, 0, 65536, 0);
    if (!shared || !page || !CloseHandle(shared) || *page != 77 ||
        VirtualAlloc(page + 2048, 4096, 0x1000, 4) != page + 2048) ExitProcess(34);
    page[2048] = 123;
    if (!UnmapViewOfFile(page)) ExitProcess(35);
    H h = OpenFileMappingA(4, 0, alias);
    if (!h || MapViewOfFile(h, 2, 0, 0, 0) || GetLastError() != 5)
        ExitProcess(21);
    volatile U *v = MapViewOfFile(h, 4, 0, 0, 0);
    if (!v || !CloseHandle(h) || *v != 42) ExitProcess(22);
    // READ_CONTROL plus every section-specific right, as used by Office.
    h = OpenFileMappingW(0x2001f, 0, name);
    volatile U *w = MapViewOfFile(h, 0x2001f, 0, 0, 0);
    if (!h || !w || !CloseHandle(h)) ExitProcess(23);
    *w = 73;
    if (*v != 73 || !UnmapViewOfFile(v) || !UnmapViewOfFile(w)) ExitProcess(24);
    ExitProcess(0);
}

static void mandatory_label(void) {
    // Self-relative SACL containing one mandatory label, null DACL.
    U sd[] = {0x80140001, 0, 0, 20, 0, 0x001c0002, 1, 0x00140011,
              1, 0x101, 0x10000000, 0x4000, 0x00080002, 0};
    struct { U bytes; void *sd; int inherit; } sa = {sizeof sa, sd, 0};
    const U rights[] = {4, 2, 4};
    const U denied[] = {2, 4, 4 | 8};
    for (U i = 0; i != 3; i++) {
        sd[8] = 1u << i;
        H h = CreateFileMappingA(~(H)0, &sa, 4, 0, 64, alias);
        if (!h) ExitProcess(60);
        sd[8] = 0; // Subsequent opens must use the captured label.
        H other = OpenFileMappingA(rights[i], 0, alias);
        if (!other || !CloseHandle(other) || OpenFileMappingA(denied[i], 0, alias) ||
            GetLastError() != 5 || !CloseHandle(h)) ExitProcess(61 + i);
    }
    const U wait = 0x100000;
    const U event_allow[] = {wait, 2, 2};
    const U event_deny[] = {2, 0x20000, wait};
    for (U i = 0; i != 3; i++) {
        sd[8] = 1u << i;
        H event = CreateEventW(&sa, 1, 0, name);
        if (!event) ExitProcess(68);
        H other = OpenEventW(event_allow[i], 0, name);
        if (!other || !CloseHandle(other) || OpenEventW(event_deny[i], 0, name) ||
            GetLastError() != 5 || !CloseHandle(event)) ExitProcess(69 + i);
    }
    sd[8] = 1;
    sd[11] = 0x1000;
    H h = CreateFileMappingW(~(H)0, &sa, 4, 0, 64, name);
    H other = OpenFileMappingA(2, 0, alias);
    if (!h || !other || !CloseHandle(other) || !CloseHandle(h)) ExitProcess(64);
    sd[4] = 48; // A lower integrity level must not override an empty DACL.
    h = CreateFileMappingW(~(H)0, &sa, 4, 0, 64, name);
    if (!h || OpenFileMappingA(4, 0, alias) || GetLastError() != 5 || !CloseHandle(h))
        ExitProcess(65);
    sd[7] = 0x00140002; // Audit ACE is not a mandatory label.
    if (CreateFileMappingA(~(H)0, &sa, 4, 0, 64, alias) || GetLastError() != 50)
        ExitProcess(66);
    sd[7] = 0x00140011;
    sd[8] = 8;
    if (CreateFileMappingA(~(H)0, &sa, 4, 0, 64, alias) || GetLastError() != 1336)
        ExitProcess(67);
}

// An empty name makes an object without a name, as programs made with Delphi do.
static void nameless(void) {
    H wide = CreateFileMappingW(~(H)0, NULL, 4, 0, 64, L""), narrow = CreateFileMappingA(~(H)0, NULL, 4, 0, 64, "");
    if (!wide || !narrow || GetLastError() == 183) ExitProcess(85);
    volatile U *first = MapViewOfFile(wide, 2, 0, 0, 0), *second = MapViewOfFile(narrow, 2, 0, 0, 0);
    if (!first || !second) ExitProcess(86);
    *first = 42;
    if (*second || !UnmapViewOfFile(first) || !UnmapViewOfFile(second) || !CloseHandle(wide) || !CloseHandle(narrow))
        ExitProcess(87);
    if (OpenFileMappingA(4, 0, "") || GetLastError() != 123) ExitProcess(88);
    wide = CreateEventW(NULL, 1, 1, L"");
    narrow = CreateEventA(NULL, 1, 0, "");
    if (!wide || !narrow || GetLastError() == 183 || WaitForSingleObject(wide, 0) ||
        WaitForSingleObject(narrow, 0) != 258 || !CloseHandle(wide) || !CloseHandle(narrow))
        ExitProcess(89);
}

void mainCRTStartup(void) {
    for (const W *arg = GetCommandLineW(); *arg; ++arg)
        if (*arg == ' ' && arg[1] == '#') child();
#ifdef _WIN64
    // Recommit an initialized page and an untouched demand-zero page.
    // The optional 'seal' mode deliberately writes the sealed page. A guest
    // supervisor should see a write fault, never exit 78.
    volatile U *sealed = VirtualAlloc(NULL, 12288, 0x3000, 4);
    if (!sealed) ExitProcess(74);
    sealed[0] = 123;
    Info region;
    if (VirtualAlloc(sealed, 8192, 0x1000, 2) != sealed ||
        VirtualQuery(sealed, &region, sizeof region) != sizeof region ||
        region.protection != 2 || region.size != 8192 ||
        sealed[0] != 123 || sealed[1024] != 0)
        ExitProcess(75);
    sealed[2048] = 45;
    for (const W *arg = GetCommandLineW(); *arg; ++arg)
        if (*arg == ' ' && arg[1] == 's' && arg[2] == 'e' && arg[3] == 'a' && arg[4] == 'l') {
            sealed[0] = 123;
            ExitProcess(78);
        }
    if (VirtualAlloc(sealed, 4096, 0x1000, 4) != sealed || sealed[0] != 123)
        ExitProcess(76);
    sealed[0] = 456;
    if (sealed[2048] != 45 || !VirtualFree(sealed, 0, 0x8000)) ExitProcess(77);
#endif
    mandatory_label();
    volatile U *data = VirtualAllocEx(~(H)0, NULL, 65536, 0x2000, 1);
    if (!data || VirtualAllocEx(~(H)0, data, 4096, 0x1000, 4) != data || *data)
        ExitProcess(72);
    *data = 42;
    if (VirtualAllocEx(0, NULL, 4096, 0x3000, 4) || GetLastError() != 6 ||
        VirtualAllocEx(37, NULL, 4096, 0x3000, 4) || GetLastError() != 6 ||
        *data != 42 || !VirtualFree(data, 0, 0x8000))
        ExitProcess(73);
    volatile U *runnable = VirtualAllocEx(~(H)0, NULL, 4096, 0x3000, 0x40);
    Info executable;
    if (!runnable || VirtualQuery(runnable, &executable, sizeof executable) != sizeof executable ||
        executable.protection != 0x40 || !VirtualFree(runnable, 0, 0x8000))
        ExitProcess(79);
    volatile U *alloc = VirtualAlloc(NULL, 65536, 0x2000, 1);
    Info info;
    if (!alloc || ((H)alloc & 65535) ||
        VirtualQuery(alloc, &info, sizeof info) != sizeof info ||
        info.size != 65536 || info.state != 0x2000 || info.kind != 0x20000 ||
        VirtualAlloc(alloc, 0, 0x1000, 4) || VirtualAlloc(alloc, 4096, 0x1000, 0) ||
        VirtualAlloc(alloc, 4096, 0x1000, 4) != alloc || *alloc) ExitProcess(37);
    *alloc = 37;
    if (VirtualAlloc(alloc, 8192, 0x80000, 4) || *alloc != 37 ||
        VirtualAlloc(alloc, 4096, 0x80000, 4) != alloc || *alloc ||
        VirtualQuery(alloc, &info, sizeof info) != sizeof info ||
        info.state != 0x1000 || info.protection != 4) ExitProcess(39);
    *alloc = 37;
    if (VirtualFree(alloc, 1, 0x8000) || *alloc != 37 || !VirtualFree(alloc, 0, 0x8000) ||
        VirtualFree(alloc, 0, 0x8000) || VirtualAlloc(alloc, 65536, 0x3000, 4) != alloc ||
        *alloc || !VirtualFree(alloc, 0, 0x8000)) ExitProcess(38);
    volatile U *shared = reserved_view();
    nameless();
    if (OpenFileMappingA(4, 0, alias) || GetLastError() != 2) ExitProcess(1);
    H h = CreateFileMappingW(~(H)0, NULL, 4, 0, 64, name);
    if (!h || GetLastError() == 183) ExitProcess(2);
    volatile U *v = MapViewOfFile(h, 2, 0, 0, 0);
    if (!v || *v || MapViewOfFile(h, 0x24, 0, 0, 0) || GetLastError() != 5)
        ExitProcess(3);
    *v = 42;
    if (VirtualAlloc(v, 1, 0x80000, 4) || *v != 42) ExitProcess(40);
    H other = CreateFileMappingA(~(H)0, NULL, 4, 0, 512, alias);
    if (!other || GetLastError() != 183 || !CloseHandle(other)) ExitProcess(4);
    if (CreateEventW(NULL, 0, 0, name) || GetLastError() != 6 ||
        OpenFileMappingW(4, 0, L"Global\\WxeNamedSectionProbe") || GetLastError() != 2 ||
        OpenFileMappingA(4, 0, "Invalid\\name") || GetLastError() != 123)
        ExitProcess(5);
    W path[260], line[] = L"probe.exe #";
    static H startup[17] = {104};
    H process[4];
    U code;
    if (sizeof(H) == 4) startup[0] = 68;
    if (!GetModuleFileNameW(0, path, 260) ||
        !CreateProcessW(path, line, NULL, NULL, 0, 0, NULL, NULL, startup, process))
        ExitProcess(6);
    if (!CloseHandle(process[1]) || WaitForSingleObject(process[0], 5000) ||
        !GetExitCodeProcess(process[0], &code) || !CloseHandle(process[0])) ExitProcess(7);
    if (code) ExitProcess(code);
    if (shared[2048] != 123 || !UnmapViewOfFile(shared)) ExitProcess(36);
    if (*v != 73) ExitProcess(8);
    volatile U *read = MapViewOfFile(h, 4, 0, 0, 0);
    if (!read || !CloseHandle(h) || !UnmapViewOfFile(v)) ExitProcess(9);
    // The last read-only view keeps the section alive.
    h = OpenFileMappingA(4, 0, alias);
    if (!h || !CloseHandle(h) || !UnmapViewOfFile(read) ||
        OpenFileMappingW(4, 0, name) || GetLastError() != 2) ExitProcess(10);
    // A non-null empty DACL grants no access to a second open.
    U sd[] = {0x80040001, 0, 0, 0, 20, 0x00080002, 0};
    struct { U bytes; void *sd; int inherit; } sa = {sizeof sa, sd, 0};
    h = CreateFileMappingA(~(H)0, &sa, 4, 0, 64, alias);
    if (!h || OpenFileMappingA(4, 0, alias) || GetLastError() != 5 ||
        CreateFileMappingW(~(H)0, NULL, 4, 0, 64, name) || GetLastError() != 5 ||
        !CloseHandle(h)) ExitProcess(11);
    ExitProcess(0);
}
