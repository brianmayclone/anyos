// SPDX-License-Identifier: MIT
// Native ARM64 file round trip. Every scratch name comes from the guest.
typedef unsigned U32;
typedef unsigned short W;
typedef unsigned long long Handle;
typedef struct { U32 lo, hi; } Time;
#define IMPORT __declspec(dllimport)
IMPORT U32 GetSystemDirectoryW(W *, U32);
IMPORT U32 GetWindowsDirectoryA(char *, U32);
IMPORT U32 GetCurrentDirectoryA(U32, char *);
IMPORT U32 GetLogicalDriveStringsW(U32, W *);
IMPORT U32 GetLogicalDriveStringsA(U32, char *);
IMPORT U32 GetTempPathW(U32, W *);
IMPORT U32 GetTempFileNameW(const W *, const W *, U32, W *);
IMPORT Handle CreateFileW(const W *, U32, U32, void *, U32, U32, Handle);
IMPORT int WriteFile(Handle, const void *, U32, U32 *, void *);
IMPORT int ReadFile(Handle, void *, U32, U32 *, void *);
IMPORT int CloseHandle(Handle);
IMPORT U32 GetCompressedFileSizeW(const W *, U32 *);
IMPORT Handle FindFirstStreamW(const W *, int, void *, U32);
IMPORT int FindNextStreamW(Handle, void *);
IMPORT int FindClose(Handle);
IMPORT U32 GetLastError(void);
IMPORT int DeleteFileW(const W *);
IMPORT int CopyFileW(const W *, const W *, int);
IMPORT int MoveFileW(const W *, const W *);
IMPORT int GetFileTime(Handle, Time *, Time *, Time *);
IMPORT int CompareFileTime(const Time *, const Time *);
IMPORT __declspec(noreturn) void ExitProcess(U32);

IMPORT int GetComputerNameExW(U32, W *, U32 *);
IMPORT void RtlGetNtVersionNumbers(U32 *, U32 *, U32 *);
IMPORT Handle VerSetConditionMask(Handle, U32, unsigned char);
IMPORT U32 RtlVerifyVersionInfo(const U32 *, U32, Handle);
IMPORT U32 NtQueryVolumeInformationFile(Handle, Handle *, void *, U32, U32);
IMPORT U32 NtDeviceIoControlFile(Handle, Handle, void *, Handle, Handle *, U32,
                                 const void *, U32, void *, U32);

typedef struct { U32 begin, data; } Function;
IMPORT void *VirtualAlloc(void *, Handle, U32, U32);
IMPORT int VirtualFree(void *, Handle, U32);
IMPORT U32 RtlAddGrowableFunctionTable(void **, Function *, U32, U32, Handle, Handle);
IMPORT void RtlGrowFunctionTable(void *, U32);
IMPORT void RtlDeleteGrowableFunctionTable(void *);
IMPORT Function *RtlLookupFunctionEntry(Handle, Handle *, void *);

// The private RX mapping is only an address range. Never execute its bytes.
// Each packed entry describes a four-instruction ARM64 leaf without a frame.
static U32 tables(void) {
    static Function entries[] = {{0x40, (4 << 2) | 1}, {0x80, (4 << 2) | 1}};
    void *page = VirtualAlloc(0, 4096, 0x3000, 0x20);
    if (!page) return 86;
    Handle base = (Handle)page, image = 0;
    void *first = 0, *next = 0;
    if (RtlAddGrowableFunctionTable(&first, entries, 0, 2, base, base + 4096) || !first)
        return 87;
    if (RtlLookupFunctionEntry(base + 0x40, &image, 0)) return 88;
    RtlGrowFunctionTable(first, 1);
    if (RtlLookupFunctionEntry(base + 0x4c, &image, 0) != entries || image != base)
        return 89;
    if (RtlLookupFunctionEntry(base + 0x50, &image, 0) ||
        RtlLookupFunctionEntry(base + 0x80, &image, 0)) return 90;
    RtlGrowFunctionTable(first, 2);
    if (RtlLookupFunctionEntry(base + 0x80, &image, 0) != entries + 1 || image != base)
        return 91;
    RtlDeleteGrowableFunctionTable(first);
    if (RtlLookupFunctionEntry(base + 0x40, &image, 0)) return 92;

    // Reuse the same metadata and range. The stale handle must not grow
    // or unregister the replacement table even if its slot was recycled.
    if (RtlAddGrowableFunctionTable(&next, entries, 1, 2, base, base + 4096) || !next)
        return 93;
    RtlGrowFunctionTable(first, 2);
    if (RtlLookupFunctionEntry(base + 0x80, &image, 0)) return 94;
    RtlDeleteGrowableFunctionTable(first);
    if (RtlLookupFunctionEntry(base + 0x40, &image, 0) != entries) return 95;
    RtlDeleteGrowableFunctionTable(next);
    if (RtlLookupFunctionEntry(base + 0x40, &image, 0) || !VirtualFree(page, 0, 0x8000))
        return 96;
    return 42;
}

IMPORT int VirtualProtect(void *, Handle, U32, U32 *);
IMPORT int FlushInstructionCache(Handle, const void *, Handle);
IMPORT Handle CreateThread(void *, Handle, U32 (*)(void *), void *, U32, U32 *);
IMPORT U32 WaitForSingleObject(Handle, U32);
IMPORT int GetExitCodeThread(Handle, U32 *);

// Two fixed, position-independent ARM64 leaves. No external input or
// relocations. Test the same address twice, never writable while in use.
extern const U32 return41[2], return42[2];
__asm__(".text\n"
        ".p2align 2\n"
        ".globl return41\n"
        "return41:\n"
        "mov w0, #41\n"
        "ret\n"
        ".globl return42\n"
        "return42:\n"
        "mov w0, #42\n"
        "ret\n");

static U32 run_leaf(void *page) {
    return ((U32 (*)(void))page)();
}

static U32 cache(void) {
    const Handle self = ~0ULL;
    if (!FlushInstructionCache(self, 0, 0)) return 110;
    U32 *page = VirtualAlloc(0, 4096, 0x3000, 4);
    if (!page) return 111;
    if (FlushInstructionCache(0, page, 8) || GetLastError() != 6) return 112;
    for (U32 pass = 0; pass < 2; ++pass) {
        U32 old, failure = 120 + 10 * pass;
        if (pass && (!VirtualProtect(page, 4096, 4, &old) || old != 0x20)) return 113;
        const U32 *leaf = pass ? return42 : return41;
        page[0] = leaf[0];
        page[1] = leaf[1];
        if (!VirtualProtect(page, 4096, 0x20, &old) || old != 4) return failure;
        if (!FlushInstructionCache(self, page, sizeof(return41))) return failure + 1;
        Handle threads[4];
        for (U32 i = 0; i < 4; ++i) {
            threads[i] = CreateThread(0, 0, run_leaf, page, 0, 0);
            if (!threads[i]) return failure + 2;
        }
        // Join every reader before returning the page to writable mode.
        for (U32 i = 0; i < 4; ++i) {
            U32 code;
            if (WaitForSingleObject(threads[i], 10000) ||
                !GetExitCodeThread(threads[i], &code) || !CloseHandle(threads[i]))
                return failure + 3;
            if (code != 41 + pass) return failure + 4;
        }
    }
    if (!VirtualFree(page, 0, 0x8000)) return 114;
    if (FlushInstructionCache(self, page, 8) || GetLastError() != 998) return 115;
    return 42;
}

IMPORT void RaiseException(U32, U32, U32, const Handle *);

// A non-leaf frame saves LR on the stack. The exception must cross it to
// reach the handler in this image. A leaf fallback cannot recover the caller.
extern const U32 bridge[5];
__asm__(".text\n"
        ".p2align 2\n"
        ".globl bridge\n"
        "bridge:\n"
        "str x30, [sp, #-16]!\n"
        "blr x0\n"
        "nop\n"
        "ldr x30, [sp], #16\n"
        "ret\n");
static void signal_test(void) { RaiseException(0xe0012345, 0, 0, 0); }

__declspec(noinline) static U32 cross_frame(void) {
    U32 old;
    U32 *page = VirtualAlloc(0, 4096, 0x3000, 4);
    if (!page) return 97;
    for (U32 i = 0; i < 5; ++i) page[i] = bridge[i];
    if (!VirtualProtect(page, 4096, 0x20, &old) ||
        !FlushInstructionCache(~0ULL, page, sizeof bridge)) return 98;
    // Packed prologue, five instructions, LR only, one 16-byte stack slot.
    Function entry = {0, 1 | (5 << 2) | (1 << 21) | (1 << 23)};
    void *table = 0;
    if (RtlAddGrowableFunctionTable(&table, &entry, 0, 1, (Handle)page, (Handle)page + 4096))
        return 99;
    RtlGrowFunctionTable(table, 1);
    volatile U32 result = 100;
    __try {
        ((void (*)(void (*)(void)))page)(signal_test);
    } __except (_exception_code() == 0xe0012345) {
        result = 42;
    }
    RtlDeleteGrowableFunctionTable(table);
    if (!VirtualFree(page, 0, 0x8000)) return 101;
    return result;
}

IMPORT W RtlCaptureStackBackTrace(U32, U32, void **, U32 *);
IMPORT U32 EventRegister(const U32 *, void *, void *, Handle *);
IMPORT U32 EventSetInformation(Handle, U32, const unsigned char *, U32);
IMPORT U32 EventUnregister(Handle);

// Keep all three call sites on the stack, including at -O2. The innermost
// return PC depends on the call site. The next two remain identical on skip.
#define FRAME __attribute__((noinline, disable_tail_calls))
FRAME static U32 trace_outer(void);
FRAME static U32 trace_middle(void);

FRAME static U32 trace_inner(void) {
    void *all[4], *skipped[3];
    all[3] = skipped[2] = (void *)-1;
    U32 sum = 0, hash = 0;
    if (RtlCaptureStackBackTrace(0, 3, all, &hash) != 3 || all[3] != (void *)-1)
        return 140;
    const Handle expected[] = {(Handle)trace_inner, (Handle)trace_middle, (Handle)trace_outer};
    for (U32 i = 0; i < 3; ++i) {
        Handle base = 0;
        Function *fn = RtlLookupFunctionEntry((Handle)all[i] - 4, &base, 0);
        if (!fn || base + fn->begin != expected[i]) return 141 + i;
        sum += (U32)(Handle)all[i];
    }
    if (sum != hash) return 144;
    if (RtlCaptureStackBackTrace(1, 2, skipped, &hash) != 2 || skipped[2] != (void *)-1)
        return 145;
    if (skipped[0] != all[1] || skipped[1] != all[2] ||
        hash != sum - (U32)(Handle)all[0]) return 146;
    if (RtlCaptureStackBackTrace(0, 0, skipped, 0) || skipped[0] != all[1]) return 147;
    return 42;
}
FRAME static U32 trace_middle(void) { return trace_inner(); }
FRAME static U32 trace_outer(void) { return trace_middle(); }

static U32 events(void) {
    static const U32 guid[4] = {0xef9d3710, 0x4adb5aca, 0x56b41381, 0x45eed61e};
    // EventProviderSetTraits includes the little-endian size and NUL.
    static const unsigned char traits[] = {6, 0, 'W', 'X', 'E', 0};
    static const unsigned char missing_nul[] = {3, 0, 'X'};
    Handle first = 0, next = 0;
    if (EventRegister(guid, 0, 0, &first) || !first) return 150;
    if (EventSetInformation(first, 2, traits, sizeof traits)) return 151;
    if (EventSetInformation(first, 2, traits, sizeof traits - 1) != 87 ||
        EventSetInformation(first, 2, missing_nul, sizeof missing_nul) != 87) return 152;
    if (EventSetInformation(first, 2, traits, sizeof traits) || EventUnregister(first))
        return 153;
    if (EventRegister(guid, 0, 0, &next) || !next || next == first) return 154;
    if (EventSetInformation(first, 2, traits, sizeof traits) != 87 ||
        EventUnregister(first) != 87) return 155;
    if (EventSetInformation(next, 2, traits, sizeof traits) || EventUnregister(next))
        return 156;
    return 42;
}

static W source[260], dest[260], temp[260];

static U32 test(void) {
    U32 major, build, size = 0;
    U32 required[71] = {sizeof required, 10};
    Handle mask = VerSetConditionMask(VerSetConditionMask(0, 2, 3), 1, 3);
    if (mask != 27 || RtlVerifyVersionInfo(required, 3, mask)) return 84;
    required[1] = 11;
    if (RtlVerifyVersionInfo(required, 3, mask) != 0xc0000059) return 85;
    RtlGetNtVersionNumbers(&major, 0, &build);
    if (major != 10 || (build >> 28) != 15 || !(build & 65535)) return 79;
    if (GetComputerNameExW(1, 0, &size) || GetLastError() != 234 || size < 2 || size > 260)
        return 80;
    U32 capacity = size;
    if (!GetComputerNameExW(1, temp, &size) || size + 1 != capacity || temp[size]) return 81;
    char text[260];
    static const W system[] = L"C:\\Windows\\System32";
    if (GetSystemDirectoryW(0, 0) != sizeof system / 2 ||
        GetSystemDirectoryW(temp, 260) != sizeof system / 2 - 1) return 61;
    for (U32 i = 0; i < sizeof system / 2; ++i) if (temp[i] != system[i]) return 62;
    if (GetWindowsDirectoryA(text, 260) != 10 || text[0] != 'C' || text[10]) return 63;
    U32 n = GetCurrentDirectoryA(260, text);
    if (!n || n >= 260 || text[n] || GetCurrentDirectoryA(0, 0) != n + 1) return 64;
    n = GetLogicalDriveStringsA(260, text);
    if (!n || n >= 260 || n != GetLogicalDriveStringsW(260, temp) ||
        text[n] || temp[n] || text[n - 1]) return 65;
    for (U32 i = 0; i < n; ++i) if (temp[i] != text[i]) return 66;

    n = GetTempPathW(260, temp);
    if (!n || n >= 260 || !GetTempFileNameW(temp, L"src", 0, source)) return 67;
    Handle file = CreateFileW(source, 0x40000000, 0, 0, 3, 0x80, 0);
    if (file == ~0ULL) return 68;
    U32 value = 0x5ca74231, got = 0;
    int ok = WriteFile(file, &value, sizeof value, &got, 0);
    if (!CloseHandle(file) || !ok || got != sizeof value) return 69;
    U32 high = 1;
    if (GetCompressedFileSizeW(source, &high) != 4 || high) return 76;
    struct { U32 lo, hi; W name[296]; } entry;
    Handle stream = FindFirstStreamW(source, 0, &entry, 0);
    if (stream == ~0ULL || entry.lo != 4 || entry.hi || entry.name[2] != '$') return 77;
    if (FindNextStreamW(stream, &entry) || GetLastError() != 38 || !FindClose(stream)) return 78;
    if (!GetTempFileNameW(temp, L"dst", 0, dest)) return 70;
    if (CopyFileW(source, dest, 1)) return 71;
    if (!CopyFileW(source, dest, 0)) return 72;
    if (!DeleteFileW(source) || !MoveFileW(dest, source)) return 73;
    dest[0] = 0;
    file = CreateFileW(source, 0x80000000, 1, 0, 3, 0x80, 0);
    if (file == ~0ULL) return 74;
    Handle io[2] = {1, 1};
    U32 device[2];
    if (NtQueryVolumeInformationFile(file, io, device, sizeof device, 4) ||
        io[0] || io[1] != sizeof device || device[0] != 7 || device[1] != 0x20) {
        CloseHandle(file);
        return 82;
    }
    // A regular file is not a reparse point.
    if (NtDeviceIoControlFile(file, 0, 0, 0, io, 0x900a8, 0, 0, temp, sizeof temp)
        != 0xc0000275 || io[0] != 0xc0000275 || io[1]) {
        CloseHandle(file);
        return 83;
    }
    Time written;
    U32 read = 0;
    ok = GetFileTime(file, 0, 0, &written) && !CompareFileTime(&written, &written) &&
         ReadFile(file, &read, sizeof read, &got, 0);
    if (!CloseHandle(file) || !ok || got != sizeof read || read != value) return 75;
    return 42;
}

void mainCRTStartup(void) {
    U32 code = tables();
    if (code == 42) code = cache();
    if (code == 42) code = cross_frame();
    if (code == 42) code = trace_outer();
    if (code == 42) code = events();
    if (code == 42) code = test();
    if (source[0] && !DeleteFileW(source) && code == 42) code = 76;
    if (dest[0]) DeleteFileW(dest);
    ExitProcess(code);
}
