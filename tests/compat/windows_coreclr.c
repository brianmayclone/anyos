// SPDX-License-Identifier: MIT
// Services that CoreCLR and the .NET SDK rely on, checked one by one. The exit
// code is the source line of the first failed check, 0 means that all passed.
#include <stdint.h>
#include <stddef.h>
typedef uint8_t U8;
typedef uint16_t W;
typedef uint32_t U;
typedef uint64_t U64;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define CHECK(x) do { if (!(x)) report(__LINE__); } while (0)
#define SELF ((H)-1)
#define THREAD ((H)-2)
API __declspec(noreturn) void ExitProcess(U);
API U GetLastError(void);
API void SetLastError(U);
API H GetStdHandle(U);
API int WriteFile(H, const void *, U, U *, void *);
API int CloseHandle(H);
API H CreateFileW(const W *, U, U, const void *, U, U, H);
API int CreateDirectoryW(const W *, const void *);
API int RemoveDirectoryW(const W *);
API int DeleteFileW(const W *);
API int GetFileSizeEx(H, int64_t *);
API int SetFilePointerEx(H, int64_t, int64_t *, U);
API int SetFileInformationByHandle(H, U, const void *, U);
API int GetFileInformationByHandleEx(H, U, void *, U);
API H CreateFileMappingW(H, const void *, U, U, U, const W *);
API H CreateEventExW(const void *, const W *, U, U);
API int SetEvent(H);
API int CreatePipe(H *, H *, const void *, U);
API int DuplicateHandle(H, H, H, H *, U, int, U);
API int ReadFile(H, void *, U, U *, void *);
API const W *GetCommandLineW(void);
API int CreateProcessW(const W *, W *, const void *, const void *, int, U, const void *, const W *, void *, void *);
API int GetExitCodeProcess(H, U *);
API int OpenProcessToken(H, U, H *);
API int GetTokenInformation(H, U, void *, U, U *);
API U WaitForSingleObject(H, U);
API H OpenProcess(U, int, U);
API U GetCurrentProcessId(void);
API int K32EnumProcessModulesEx(H, H *, U, U *, U);
API int K32GetModuleInformation(H, H, void *, U);
API U K32GetModuleBaseNameW(H, H, W *, U);
API U K32GetModuleFileNameExW(H, H, W *, U);
API void *VirtualAlloc(void *, size_t, U, U);
API int VirtualFree(void *, size_t, U);
API int GetSystemTimes(U64 *, U64 *, U64 *);
API U GetEnvironmentVariableW(const W *, W *, U);
API int LCMapStringEx(const W *, U, const W *, int, void *, int, const void *, void *, intptr_t);
API int CompareStringEx(const W *, U, const W *, int, const W *, int, const void *, void *, intptr_t);
API int FindNLSStringEx(const W *, U, const W *, int, const W *, int, int *, const void *, void *, intptr_t);
API int FindStringOrdinal(U, const W *, int, const W *, int, int);
API int GetLocaleInfoEx(const W *, U, W *, int);
API U VerLanguageNameW(U, W *, U);
API int SetConsoleOutputCP(U);
API U GetConsoleOutputCP(void);
API int SetConsoleTitleW(const W *);
API U GetConsoleTitleW(W *, U);
API U GetActiveProcessorCount(W);
API int GetNumaHighestNodeNumber(U *);
API void FlushProcessWriteBuffers(void);
API void *_aligned_malloc(size_t, size_t);
API void _aligned_free(void *);
API double sinh(double);
API double tanh(double);
API double acosh(double);
API double fma(double, double, double);

int _fltused = 0x9875;

typedef struct { W length, capacity; const W *text; } NtString;
typedef struct { uintptr_t status, information; } IoStatus;
API U NtQueryDirectoryFile(H, H, void *, void *, IoStatus *, void *, U, U, U8, const NtString *, U8);

typedef struct { U size; H root; const NtString *name; U flags; void *security, *qos; } NtAttributes;
API U NtCreateFile(H *, U, const NtAttributes *, IoStatus *, void *, U, U, U, U, void *, U);
API U NtQueryInformationFile(H, IoStatus *, void *, U, U);

typedef __declspec(align(16)) struct { U8 raw[1232]; } Context;
typedef struct { U begin, end, unwind; } Function;
typedef Function *(*Lookup)(U64, void *);
API U8 RtlInstallFunctionTableCallback(U64, U64, U, Lookup, void *, const W *);
API U8 RtlDeleteFunctionTable(Function *);
API Function *RtlLookupFunctionEntry(U64, U64 *, void *);
API void *RtlVirtualUnwind(U, U64, U64, Function *, Context *, void **, U64 *, void *);
API void RtlCaptureContext(Context *);
API __declspec(noreturn) void RtlRestoreContext(Context *, void *);
API __declspec(noreturn) void RtlUnwindEx(void *, void *, void *, void *, Context *, void *);
API void *AddVectoredExceptionHandler(U, int (*)(void **));
API U RemoveVectoredExceptionHandler(void *);
API void RaiseException(U, U, U, const uintptr_t *);

static __declspec(noreturn) void report(U line) {
    char text[] = "coreclr check failed in line 00000, error 00000\n";
    U error = GetLastError(), n;
    for (U i = 0, a = line, b = error; i < 5; ++i, a /= 10, b /= 10) {
        text[33 - i] = '0' + a % 10;
        text[46 - i] = '0' + b % 10;
    }
    WriteFile(GetStdHandle(-11u), text, sizeof text - 1, &n, 0);
    ExitProcess(line);
}
void *memset(void *p, int c, size_t n) {
    volatile U8 *b = p;
    while (n--) *b++ = (U8)c;
    return p;
}
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static U64 at(const Context *c, U offset) { return *(const U64 *)(c->raw + offset); }
enum { RSP = 152, RBX = 144, RIP = 248 };

// Names an open directory lists, joined by '|', in the order returned
static U list(H dir, const W *pattern, U8 restart, U room, U8 single, W *out) {
    static __declspec(align(8)) U8 buffer[4096];
    NtString name = {0, 0, pattern};
    if (pattern) while (pattern[name.length / 2]) name.length += 2;
    U n = 0, status;
    IoStatus io;
    for (;;) {
        status = NtQueryDirectoryFile(dir, 0, 0, 0, &io, buffer, room, 2, single, pattern ? &name : 0, restart);
        restart = 0;
        if (status) break;
        for (const U8 *e = buffer;; e += *(const U *)e) {
            const W *text = (const W *)(e + 68);
            U units = *(const U *)(e + 60) / 2;
            if (text[0] != '.' || units > 2) {
                for (U i = 0; i < units; ++i) out[n++] = text[i];
                out[n++] = '|';
            }
            if (!*(const U *)e) break;
        }
    }
    out[n] = 0;
    return status;
}

static U open_below(H root, const W *text, H *out) {
    NtString name = {0, 0, text};
    while (text[name.length / 2]) name.length += 2;
    name.capacity = name.length;
    NtAttributes oa = {sizeof oa, root, &name, 64, 0, 0};
    IoStatus io;
    return NtCreateFile(out, 0x100001, &oa, &io, 0, 0, 7, 1, 0x4021, 0, 0); // open a directory to list it
}

// .NET opens the folders below a folder by name and the handle of the parent.
static void below(void) {
    static const W *const made[] = {L"C:\\coreclr-tree", L"C:\\coreclr-tree\\one", L"C:\\coreclr-tree\\one\\two",
                                    L"C:\\coreclr-tree\\one\\two\\three"};
    W found[100];
    H root, one, two, again;
    for (U i = 0; i < 4; ++i) CreateDirectoryW(made[i], 0);
    H file = CreateFileW(L"C:\\coreclr-tree\\file", 0xc0000000, 7, 0, 2, 0, 0);
    CHECK(file != SELF);
    root = CreateFileW(made[0], 1, 7, 0, 3, 0x02000000, 0);
    CHECK(root != SELF);
    CHECK(!open_below(root, L"one", &one) && list(one, 0, 0, 4096, 0, found) == 0x80000006 && same(found, L"two|"));
    CHECK(!open_below(one, L"TWO", &two) && list(two, 0, 0, 4096, 0, found) == 0x80000006 && same(found, L"three|"));
    CHECK(CloseHandle(two) && !open_below(root, L"one\\two", &two));
    CHECK(list(two, 0, 0, 4096, 0, found) == 0x80000006 && same(found, L"three|"));
    CHECK(!open_below(two, L"", &again) && list(again, 0, 0, 4096, 0, found) == 0x80000006 && same(found, L"three|"));
    CHECK(CloseHandle(again));
    CHECK(open_below(root, L"two", &again) == 0xc0000034);
    CHECK(open_below(root, L"\\one", &again) == 0xc000003b);
    CHECK(open_below(file, L"one", &again) == 0xc0000024);
    CHECK(open_below((H)0x7ff0, L"one", &again) == 0xc0000008);
    CHECK(CloseHandle(file) && CloseHandle(root) && CloseHandle(one) && CloseHandle(two));
    CHECK(DeleteFileW(L"C:\\coreclr-tree\\file"));
    for (U i = 4; i--;) CHECK(RemoveDirectoryW(made[i]));
}

static void files(void) {
    static const W *const names[] = {L"C:\\coreclr-test\\alpha.csproj", L"C:\\coreclr-test\\beta.cs", L"C:\\coreclr-test\\plain"};
    W found[400];
    CreateDirectoryW(L"C:\\coreclr-test", 0);
    for (U i = 0; i < 3; ++i) {
        H f = CreateFileW(names[i], 0xc0000000, 0, 0, 2, 0, 0);
        CHECK(f != SELF);
        U n;
        CHECK(WriteFile(f, "0123456789", 10, &n, 0) && n == 10);
        int64_t size = 4, pos;
        CHECK(SetFileInformationByHandle(f, 6, &size, 8)); // FileEndOfFileInfo
        CHECK(GetFileSizeEx(f, &size) && size == 4);
        CHECK(SetFilePointerEx(f, 0, &pos, 1) && pos == 10);
        size = -1;
        CHECK(!SetFileInformationByHandle(f, 6, &size, 8) && GetLastError() == 87);
        // 2020-01-01 as time of the last write, everything else unchanged
        struct { U64 created, accessed, written, changed; U attributes, pad; } basic =
            {(U64)-1, (U64)-1, 132223104000000000ull, (U64)-1, 0, 0}, now;
        CHECK(SetFileInformationByHandle(f, 0, &basic, sizeof basic));
        CHECK(GetFileInformationByHandleEx(f, 0, &now, sizeof now) && now.written == basic.written);
        // .NET passes zeroed attributes without a length.
        struct { U length; void *descriptor; int inherit; } attributes = {0, 0, 0};
        H map = CreateFileMappingW(f, &attributes, 2, 0, 0, 0);
        CHECK(map && CloseHandle(map) && CloseHandle(f));
    }
    H dir = CreateFileW(L"C:\\coreclr-test", 1, 7, 0, 3, 0x02000000, 0);
    CHECK(dir != SELF);
    CHECK(list(dir, 0, 0, 4096, 0, found) == 0x80000006 && same(found, L"alpha.csproj|beta.cs|plain|"));
    CHECK(list(dir, 0, 0, 4096, 0, found) == 0x80000006 && !*found);
    CHECK(list(dir, 0, 1, 110, 0, found) == 0x80000006 && same(found, L"alpha.csproj|beta.cs|plain|"));
    CHECK(list(dir, 0, 1, 4096, 1, found) == 0x80000006 && same(found, L"alpha.csproj|beta.cs|plain|"));
    CHECK(list(dir, L"*.*proj", 1, 4096, 0, found) == 0x80000006 && same(found, L"alpha.csproj|"));
    CHECK(list(dir, L"<.CS", 1, 4096, 0, found) == 0x80000006 && same(found, L"beta.cs|"));
    CHECK(list(dir, L"<\"*", 1, 4096, 0, found) == 0x80000006 && same(found, L"alpha.csproj|beta.cs|plain|"));
    CHECK(list(dir, L"plain>>>", 1, 4096, 0, found) == 0x80000006 && same(found, L"plain|"));
    CHECK(list(dir, L"beta>>.c?", 1, 4096, 0, found) == 0x80000006 && same(found, L"beta.cs|"));
    CHECK(list(dir, L"nothing", 1, 4096, 0, found) == 0xc000000f);
    CHECK(list(dir, 0, 1, 80, 0, found) == 0x80000005); // room for no complete entry
    CHECK(CloseHandle(dir));
    // The handle value is used again, its old listing must be gone.
    H other = CreateFileW(L"C:\\Windows", 1, 7, 0, 3, 0x02000000, 0);
    CHECK(other != SELF && list(other, L"system32", 0, 4096, 0, found) == 0x80000006 && *found);
    CHECK(CloseHandle(other));
    for (U i = 0; i < 3; ++i) CHECK(DeleteFileW(names[i]));
    CHECK(RemoveDirectoryW(L"C:\\coreclr-test"));
}

static void system(void) {
    W text[260];
    CHECK(GetEnvironmentVariableW(L"OS", text, 260) == 10 && same(text, L"Windows_NT"));
    H process = OpenProcess(0x410, 0, GetCurrentProcessId()), modules[64];
    U needed = 0;
    CHECK(process);
    CHECK(K32EnumProcessModulesEx(process, 0, 0, &needed, 3) && needed >= 8);
    CHECK(K32EnumProcessModulesEx(process, modules, sizeof modules, &needed, 3));
    struct { void *base; U size; void *entry; } info;
    CHECK(K32GetModuleInformation(process, modules[0], &info, sizeof info) && (H)info.base == modules[0] && info.size);
    CHECK(K32GetModuleBaseNameW(process, modules[0], text, 260) == 11 && same(text, L"coreclr.exe"));
    CHECK(K32GetModuleFileNameExW(process, modules[0], text, 260) > 11);
    CHECK(CloseHandle(process));
    // MAXIMUM_ALLOWED | SYNCHRONIZE | EVENT_MODIFY_STATE
    H event = CreateEventExW(0, 0, 0, 0x2100002);
    CHECK(event && WaitForSingleObject(event, 0) == 258 && SetEvent(event) && !WaitForSingleObject(event, 0));
    CHECK(CloseHandle(event));
    H named = CreateEventExW(0, L"coreclr-test-event", 1, 0x2100002), again;
    CHECK(named && GetLastError() == 0);
    again = CreateEventExW(0, L"coreclr-test-event", 0, 0x2000000);
    CHECK(again && GetLastError() == 183 && SetEvent(again) && !WaitForSingleObject(named, 0));
    CHECK(CloseHandle(again) && CloseHandle(named));
    CHECK(!CreateEventExW(0, 0, 0, 0x4) && GetLastError() == 87);
    H token;
    U8 owner[128];
    CHECK(OpenProcessToken(SELF, 0x2000000, &token) && GetTokenInformation(token, 1, owner, sizeof owner, &needed));
    CHECK(CloseHandle(token));
    CHECK(!OpenProcessToken(SELF, 0x4000000, &token) && GetLastError() == 5);
    U64 idle, kernel, user;
    CHECK(GetSystemTimes(&idle, &kernel, &user) && kernel >= idle && kernel + user > 0);
    U node = 99;
    CHECK(GetNumaHighestNodeNumber(&node) && node < 64 && GetActiveProcessorCount(0xffff) >= 1);
    FlushProcessWriteBuffers();
    CHECK(GetConsoleOutputCP() == 65001 && SetConsoleOutputCP(65001) && !SetConsoleOutputCP(12345));
    CHECK(SetConsoleTitleW(L"coreclr") && GetConsoleTitleW(text, 260) == 7 && same(text, L"coreclr"));
    void *p = _aligned_malloc(100, 256);
    CHECK(p && !((H)p & 255));
    _aligned_free(p);
}

// Start this program again with redirected streams, as Process.Start does.
static void child(void) {
    struct { U length; void *descriptor; int inherit; } none = {0, 0, 0}, inherited = {0, 0, 1};
    H tmp, read, write, input, feed;
    CHECK(CreatePipe(&tmp, &write, &inherited, 0) && DuplicateHandle(SELF, tmp, SELF, &read, 0, 0, 2) && CloseHandle(tmp));
    CHECK(CreatePipe(&input, &tmp, &inherited, 0) && DuplicateHandle(SELF, tmp, SELF, &feed, 0, 0, 2) && CloseHandle(tmp));
    struct { U size; W *text[3]; U rest[7], flags; W show, extra; U8 *more; H streams[3]; } start = {0};
    _Static_assert(sizeof start == 104, "STARTUPINFOW");
    struct { H process, thread; U pid, tid; } made;
    start.size = sizeof start, start.flags = 0x100;
    start.streams[0] = input, start.streams[1] = start.streams[2] = write;
    W line[] = L"\"C:\\coreclr.exe\" child", directory[] = L"C:\\Windows";
    CHECK(CreateProcessW(0, line, &none, &none, 1, 0x08000400, 0, directory, &start, &made));
    CHECK(CloseHandle(input) && CloseHandle(write));
    U n, code, mode = 0;
    char text[16];
    IoStatus io;
    CHECK(!NtQueryInformationFile(read, &io, &mode, 4, 16) && mode == 0x20 && io.information == 4);
    CHECK(NtQueryInformationFile(read, &io, &mode, 3, 16) == 0xc0000004);
    H file = CreateFileW(L"C:\\coreclr.exe", 0x80000000, 1, 0, 3, 0x40000000, 0);
    CHECK(!NtQueryInformationFile(file, &io, &mode, 4, 16) && mode == 0 && CloseHandle(file));
    CHECK(WriteFile(feed, "ping", 4, &n, 0) && CloseHandle(feed));
    CHECK(ReadFile(read, text, sizeof text, &n, 0) && n == 4 && text[0] == 'p' && text[3] == 'g');
    CHECK(!ReadFile(read, text, sizeof text, &n, 0) && GetLastError() == 109);
    CHECK(!WaitForSingleObject(made.process, 10000) && GetExitCodeProcess(made.process, &code) && code == 7);
    CHECK(CloseHandle(made.thread) && CloseHandle(made.process) && CloseHandle(read));
}

static int key_order(const W *a, const W *b, U flags) {
    U8 x[200], y[200];
    int n = LCMapStringEx(L"en-US", 0x400 | flags, a, -1, x, 200, 0, 0, 0);
    int m = LCMapStringEx(L"en-US", 0x400 | flags, b, -1, y, 200, 0, 0, 0);
    CHECK(n > 0 && m > 0 && n == LCMapStringEx(L"en-US", 0x400 | flags, a, -1, 0, 0, 0, 0, 0));
    for (int i = 0; i < n && i < m; ++i)
        if (x[i] != y[i]) return x[i] < y[i] ? 1 : 3;
    return n == m ? 2 : n < m ? 1 : 3;
}
static U hash(const W *s, U flags) {
    U value = 0;
    CHECK(LCMapStringEx(L"", 0x40000 | flags, s, -1, &value, 4, 0, 0, 0));
    return value;
}
static void language(void) {
    static const W *const words[] = {L"", L"a", L"A", L"ab", L"aB", L"Ab", L"b", L"B1", L"\xe4", L"\xc4", L"z", L"Za"};
    for (U i = 0; i < 12; ++i)
        for (U j = 0; j < 12; ++j)
            for (U fold = 0; fold < 2; ++fold) {
                int order = CompareStringEx(L"en-US", fold, words[i], -1, words[j], -1, 0, 0, 0);
                CHECK(order && key_order(words[i], words[j], fold) == order);
                CHECK(order != 2 || hash(words[i], fold) == hash(words[j], fold));
            }
    CHECK(hash(L"abc", 0) != hash(L"ABC", 0) && hash(L"abc", 0) != hash(L"abd", 0));
    int length = 0;
    CHECK(FindNLSStringEx(L"", 0x400001, L"One two TWO", -1, L"two", -1, &length, 0, 0, 0) == 4 && length == 3);
    CHECK(FindNLSStringEx(L"", 0x800001, L"One two TWO", -1, L"two", -1, 0, 0, 0, 0) == 8);
    CHECK(FindNLSStringEx(L"", 0x100000, L"One two", -1, L"one", -1, 0, 0, 0, 0) == -1);
    CHECK(FindStringOrdinal(0x200000, L"file.txt", -1, L".TXT", -1, 1) == 4);
    CHECK(FindStringOrdinal(0x400000, L"abc", -1, L"abcd", -1, 0) == -1);
    W text[80];
    CHECK(GetLocaleInfoEx(L"zh-CN", 0x6d, text, 80) && same(text, L"zh-Hans"));
    CHECK(GetLocaleInfoEx(L"zh-Hant", 0x6d, text, 80) && same(text, L"zh"));
    CHECK(GetLocaleInfoEx(L"zh-Hans", 0x5c, text, 80) && same(text, L"zh-Hans"));
    CHECK(GetLocaleInfoEx(L"cs-CZ", 0x5c, text, 80) == 6 && !GetLocaleInfoEx(L"xx-YY", 0x5c, text, 80));
    CHECK(VerLanguageNameW(0x409, text, 80) == 23 && same(text, L"English (United States)"));
    CHECK(sinh(0.0) == 0.0 && tanh(100.0) == 1.0 && acosh(1.0) == 0.0);
    CHECK(fma(134217729.0, 134217729.0, -18014398777917440.0) == 1.0);
}

// Generated code: push rbx, sub rsp 32, int3, add rsp 32, pop rbx, ret. Its unwind
// data follows, and the function record is only available from the callback.
static Function dynamic;
static U asked;
static Function *find(U64 pc, void *context) {
    ++asked;
    U64 rva = pc - (U64)context;
    return rva >= dynamic.begin && rva < dynamic.end ? &dynamic : 0;
}
static void unwinding(void) {
    static const U8 code[] = {0x53, 0x48, 0x83, 0xec, 0x20, 0xcc, 0x48, 0x83, 0xc4, 0x20, 0x5b, 0xc3};
    static const U8 info[] = {1, 5, 2, 0, 5, 0x32, 1, 0x30};
    U8 *page = VirtualAlloc(0, 65536, 0x3000, 0x40);
    CHECK(page);
    for (U i = 0; i < sizeof code; ++i) page[i] = code[i];
    for (U i = 0; i < sizeof info; ++i) page[64 + i] = info[i];
    dynamic = (Function){0, sizeof code, 64};
    U64 id = (U64)page | 3, base = 0;
    CHECK(RtlInstallFunctionTableCallback(id, (U64)page, 65536, find, page, 0));
    CHECK(RtlLookupFunctionEntry((U64)page + 5, &base, 0) == &dynamic && base == (U64)page && asked);
    CHECK(!RtlLookupFunctionEntry((U64)page + 100, &base, 0));
    // Stop after each instruction boundary and expect the same caller.
    static const struct { U pc, slots; int pushed; } stops[] = {{0, 0, 0}, {1, 1, 1}, {5, 5, 1}, {6, 5, 1}, {10, 1, 1}, {11, 0, 0}};
    for (U i = 0; i < 6; ++i) {
        volatile U64 stack[12];
        for (U k = 0; k < 12; ++k) stack[k] = 0x1000 + k;
        Context c;
        RtlCaptureContext(&c);
        U slot = 6; // the return address
        *(U64 *)(c.raw + RSP) = (U64)(stack + slot - stops[i].slots);
        *(U64 *)(c.raw + RBX) = 7;
        void *data;
        U64 frame;
        CHECK(!RtlVirtualUnwind(0, (U64)page, (U64)page + stops[i].pc, &dynamic, &c, &data, &frame, 0));
        CHECK(at(&c, RIP) == 0x1000 + slot && at(&c, RSP) == (U64)(stack + slot + 1));
        CHECK(at(&c, RBX) == (stops[i].pushed ? 0x1000 + slot - 1 : 7));
    }
    CHECK(RtlDeleteFunctionTable((Function *)id) && !RtlLookupFunctionEntry((U64)page + 5, &base, 0));
    CHECK(VirtualFree(page, 0, 0x8000));
}

// A handler may leave a dispatch for good. That must work any number of times.
static Context resume;
static volatile U left;
static int leave(void **info) {
    if (*(U *)info[0] != 0xe0000042) return 0;
    ++left;
    RtlRestoreContext(&resume, 0);
}
static void leaving(void) {
    void *handler = AddVectoredExceptionHandler(1, leave);
    CHECK(handler);
    RtlCaptureContext(&resume);
    if (left < 100) RaiseException(0xe0000042, 0, 0, 0);
    CHECK(left == 100 && RemoveVectoredExceptionHandler(handler));
}

// RtlUnwindEx outside of any exception, across a frame with a cleanup
API int __C_specific_handler(void *, void *, void *, void *);
static volatile U cleaned;
static Context caller, scratch;
static __declspec(noinline) void inner(void) {
    __try {
        Context c;
        void *data;
        U64 frame, base;
        // The establisher frame of the function that calls RtlCaptureContext(&caller)
        for (U i = 0; i < sizeof c; ++i) c.raw[i] = caller.raw[i];
        U64 pc = at(&c, RIP);
        Function *f = RtlLookupFunctionEntry(pc, &base, 0);
        CHECK(f);
        RtlVirtualUnwind(0, base, pc, f, &c, &data, &frame, 0);
        RtlUnwindEx((void *)frame, (void *)pc, 0, (void *)5, &scratch, 0);
    } __finally {
        cleaned += 1;
    }
}
static __declspec(noinline) void direct(void) {
    static volatile U passes;
    scratch.raw[0x300] = scratch.raw[1231] = 0x5a;
    RtlCaptureContext(&caller);
    if (!passes++) inner();
    CHECK(passes == 2 && cleaned == 1);
    // Free Pascal reserves less than a whole CONTEXT.
    CHECK(scratch.raw[0x300] == 0x5a && scratch.raw[1231] == 0x5a);
}

void start(void) {
    const W *line = GetCommandLineW();
    U end = 0;
    while (line[end]) ++end;
    if (end > 6 && same(line + end - 5, L"child")) {
        char text[16];
        U n;
        if (ReadFile(GetStdHandle(-10u), text, 4, &n, 0)) WriteFile(GetStdHandle(-11u), text, n, &n, 0);
        ExitProcess(7);
    }
    files();
    below();
    system();
    child();
    language();
    unwinding();
    leaving();
    direct();
    static const char text[] = "coreclr services passed\n";
    U n;
    WriteFile(GetStdHandle(-11u), text, sizeof text - 1, &n, 0);
    ExitProcess(0);
}
