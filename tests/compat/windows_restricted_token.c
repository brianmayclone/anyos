// SPDX-License-Identifier: MIT
// Processes with a restricted token. They check for themselves that the
// kernel refuses files, processes and named objects, also when they call its
// service directly, and that inherited handles keep working.
#define I __declspec(dllimport)
typedef unsigned short W;
typedef unsigned char u8;
typedef __UINTPTR_TYPE__ P;
typedef unsigned long long u64;
typedef unsigned u32;
I void __stdcall ExitProcess(u32);
I W *__stdcall GetCommandLineW(void);
I int __stdcall CloseHandle(P);
I P __stdcall LoadLibraryExW(const W *, P, u32);
I P __stdcall GetProcAddress(P, const char *);
I u32 __stdcall GetModuleFileNameW(void *, W *, u32);
I int __stdcall CreateProcessW(const W *, W *, void *, void *, int, u32, void *, const W *, void *, void *);
I u32 __stdcall WaitForSingleObject(P, u32);
I int __stdcall GetExitCodeProcess(P, u32 *);
I u32 __stdcall ResumeThread(P);
I u32 __stdcall GetLastError(void);
I P __stdcall OpenProcess(u32, int, u32);
I u32 __stdcall GetCurrentProcessId(void);
I int __stdcall GlobalMemoryStatusEx(void *);
I u32 __stdcall NtQueryInformationProcess(P, u32, void *, u32, u32 *);
I u32 __stdcall NtOpenFile(P *, u32, const void *, void *, u32, u32);
I u32 __stdcall NtCreateFile(P *, u32, const void *, void *, void *, u32, u32, u32, u32, void *, u32);
I P __stdcall CreateFileW(const W *, u32, u32, void *, u32, u32, P);
I int __stdcall DeleteFileW(const W *);
I P __stdcall CreateNamedPipeW(const W *, u32, u32, u32, u32, u32, u32, const void *);
I P __stdcall CreateEventW(void *, int, int, const W *);
I P __stdcall OpenEventW(u32, int, const W *);
I int __stdcall SetEvent(P);
I P __stdcall CreateThread(void *, P, u32 (__stdcall *)(void *), void *, u32, u32 *);
I int __stdcall OpenProcessToken(P, u32, P *);
I int __stdcall DuplicateTokenEx(P, u32, void *, u32, u32, P *);
I int __stdcall CreateRestrictedToken(P, u32, u32, const void *, u32, const void *, u32, const void *, P *);
I int __stdcall GetTokenInformation(P, u32, void *, u32, u32 *);
I int __stdcall InitializeAcl(void *, u32, u32);
I int __stdcall IsValidAcl(void *);
I int __stdcall AddMandatoryAce(void *, u32, u32, u32, const void *);
I void __stdcall BuildTrusteeWithSidW(void *, const void *);
I int __stdcall DuplicateHandle(P, P, P, P *, u32, int, u32);
I int __stdcall GetHandleInformation(P, u32 *);
I int __stdcall SetHandleInformation(P, u32, u32);
I int __stdcall SetTokenInformation(P, u32, const void *, u32);
I int __stdcall AdjustTokenPrivileges(P, int, const void *, u32, void *, u32 *);
I int __stdcall IsTokenRestricted(P);
I int __stdcall SetThreadToken(const P *, P);
I int __stdcall OpenThreadToken(P, u32, int, P *);
I int __stdcall RevertToSelf(void);
I int __stdcall CheckTokenMembership(P, const void *, int *);
I int __stdcall CreateProcessAsUserW(P, const W *, W *, void *, void *, int, u32, void *, const W *, void *, void *);
#define CHECK(x) do { ++step; if (!(x)) ExitProcess(step); } while (0)
typedef struct { const void *sid; u32 attributes; } Entry;
typedef struct { P process, thread; u32 pid, tid; } Child;
static const struct { u8 head[8]; u32 sub[2]; } nobody = {{1, 1, 0, 0, 0, 0, 0, 0}, {0}},
    everyone = {{1, 1, 0, 0, 0, 0, 0, 1}, {0}}, low = {{1, 1, 0, 0, 0, 0, 0, 16}, {0x1000}},
    medium = {{1, 1, 0, 0, 0, 0, 0, 16}, {0x2000}}, untrusted = {{1, 1, 0, 0, 0, 0, 0, 16}, {0}};
static const W existing[] = L"C:\\Windows\\System32\\ntdll.dll", fresh[] = L"C:\\wxe-restricted.tmp",
    name[] = L"wxe-restricted-event";
static W path[300], line[300];
enum { A = sizeof(P) / 4 }; // words of a pointer
static P startup[A == 2 ? 13 : 17];
static u32 path_length;

// The service itself, without the library in between
#ifdef _WIN64
__attribute__((naked)) static P service(u32 op, P handle, P bits) {
    __asm__("movq %rcx, %r10\n movl $0x31d, %eax\n syscall\n ret");
}
#endif
static P reading(void) { return CreateFileW(existing, 0x80000000u, 1, 0, 3, 0, 0); }
static P writing(void) { return CreateFileW(fresh, 0x40000000u, 0, 0, 2, 0, 0); }
// The status of opening `path` as a folder, or of creating it
static u32 nt_open(const W *path, int create) {
    struct { unsigned short length, capacity; const W *text; } text = {0, 0, path};
    while (path[text.length]) ++text.length;
    text.capacity = text.length *= 2;
    struct { u32 size; P root; const void *name; u32 flags; void *security, *qos; } object = {sizeof object, 0, &text, 0x40, 0, 0};
    P handle, io[2];
    u32 status = create ? NtCreateFile(&handle, 0x80100080, &object, io, 0, 0x80, 7, 2, 0x20, 0, 0)
                        : NtOpenFile(&handle, 0x80100080, &object, io, 7, 0x21);
    if (!status) CloseHandle(handle);
    return status;
}
static int refused(P handle) { return handle == (P)-1 && GetLastError() == 5; }
static u32 __stdcall in_thread(void *arg) { (void)arg; return refused(reading()) ? 7 : 8; }
static int start(P token, u32 flags, W role, P event, P parent, Child *out) {
    u32 n = path_length;
    for (u32 i = 0; i < n; ++i) line[i] = path[i];
    line[n++] = ' ';
    line[n++] = role;
    for (u64 v = (u64)event << 32 | (u32)parent, i = 0; i < 16; ++i, v <<= 4) line[n++] = 'a' + (v >> 60);
    line[n] = 0;
    return token ? CreateProcessAsUserW(token, path, line, 0, 0, 1, flags, 0, 0, startup, out)
                 : CreateProcessW(path, line, 0, 0, 1, flags, 0, 0, startup, out);
}
static u32 level(P token) {
    u32 data[16], n;
    return GetTokenInformation(token, 25, data, sizeof data, &n) ? *(u32 *)(*(u8 **)data + 8) : ~0u;
}
static u32 finish(P process) {
    u32 code = ~0u;
    return !WaitForSingleObject(process, 20000) && GetExitCodeProcess(process, &code) ? code : ~0u;
}

// Every token holds SeChangeNotifyPrivilege until somebody removes it.
static void privileges(void) {
    u32 step = 60, all[8], before[8], n = 0;
    P token, copy = 0, other;
    CHECK(OpenProcessToken((P)-1, 0xb, &token) && DuplicateTokenEx(token, 0x28, 0, 1, 1, &copy));
    CHECK(GetTokenInformation(copy, 3, all, sizeof all, &n) && n == 16);
    CHECK(all[0] == 1 && all[1] == 23 && !all[2] && all[3] == 3);
    all[3] = 0;
    CHECK(!AdjustTokenPrivileges(copy, 0, all, 4, before, &n) && GetLastError() == 122 && n == 16);
    CHECK(AdjustTokenPrivileges(copy, 0, all, sizeof before, before, &n) && !GetLastError());
    CHECK(before[0] == 1 && before[1] == 23 && before[3] == 3);
    CHECK(GetTokenInformation(copy, 3, all, sizeof all, &n) && all[0] == 1 && all[3] == 1);
    CHECK(AdjustTokenPrivileges(copy, 0, &(u32[]){1, 19, 0, 2}, 0, 0, 0) && GetLastError() == 1300);
    all[3] = 4; // SE_PRIVILEGE_REMOVED
    CHECK(AdjustTokenPrivileges(copy, 0, all, 0, 0, 0) && !GetLastError());
    CHECK(GetTokenInformation(copy, 3, all, sizeof all, &n) && n == 4 && !all[0]);
    CHECK(AdjustTokenPrivileges(copy, 0, before, 0, 0, 0) && GetLastError() == 1300);
    // The copy was changed, not the token of the process.
    CHECK(GetTokenInformation(token, 3, all, sizeof all, &n) && n == 16 && all[3] == 3);
    CHECK(CreateRestrictedToken(token, 1, 0, 0, 0, 0, 0, 0, &other));
    CHECK(GetTokenInformation(other, 3, all, sizeof all, &n) && n == 16 && CloseHandle(other));
    CHECK(CreateRestrictedToken(token, 0, 0, 0, 1, all + 1, 0, 0, &other));
    CHECK(GetTokenInformation(other, 3, all, sizeof all, &n) && n == 4 && CloseHandle(other));
    CHECK(CloseHandle(copy) && CloseHandle(token));
}

// What a sandboxed process reads about itself: the size of the memory and
// the list of its handles.
static int knows_itself(P event) {
    u32 memory[16] = {64}, table[512], bytes = 0, found = 0;
    if (!GlobalMemoryStatusEx(memory) || !memory[2]) return 0;
    if (NtQueryInformationProcess((P)-1, 58, table, 0, &bytes) != 0xc0000004 || !bytes) return 0;
    if (NtQueryInformationProcess((P)-1, 58, table, sizeof table, &bytes) || bytes % 4) return 0;
    for (u32 i = 0; i < bytes / 4; ++i) found += table[i] == (u32)event;
    return found == 1;
}

// Nothing is left but the handles it was given.
static void locked(P event, u32 parent) {
    u32 step = 100, code = 0, n;
    int member = 1;
    P token, thread;
    Child child;
    u8 data[256];
    // The first thread still has the rights its creator gave it.
    P file = reading();
    CHECK(file != (P)-1 && CloseHandle(file));
    CHECK(nt_open(L"\\??\\C:\\Windows\\System32\\ntdll.dll", 0) == 0xc0000103);
    CHECK(RevertToSelf());
    CHECK(refused(reading()));
    CHECK(refused(writing()));
    // It does not learn whether a name exists, or whether it is a folder.
    CHECK(nt_open(L"\\??\\C:\\Windows\\System32\\ntdll.dll", 0) == 0xc0000022);
    CHECK(nt_open(L"\\??\\C:\\Windows\\System32\\ntdll.dll", 1) == 0xc0000022);
    CHECK(nt_open(L"\\??\\C:\\Windows", 1) == 0xc0000022);
    CHECK(nt_open(L"\\??\\C:\\wxe-no-such-name", 0) == 0xc0000022);
    CHECK(!OpenProcess(0x1000, 0, parent) && GetLastError() == 5);
    CHECK(!OpenProcess(0x2000000, 0, parent) && GetLastError() == 5); // MAXIMUM_ALLOWED
    CHECK(!OpenEventW(0x100000, 0, name) && GetLastError() == 5);
    CHECK(!start(0, 0, '-', 0, 0, &child));
    thread = CreateThread(0, 0, in_thread, 0, 0, 0);
    CHECK(thread && !WaitForSingleObject(thread, 10000));
    // Asking the kernel directly changes nothing.
#ifdef _WIN64
    CHECK(service(2, 0, 0x4000ull << 32) && refused(reading()));
    CHECK(service(4, 0, 0x4000ull << 32) && refused(reading()));
    CHECK(service(3, 0, 0) && refused(reading()));
    CHECK(!service(5, parent, 0x4000ull << 32));
#endif
    CHECK(OpenProcessToken((P)-1, 0x88, &token) && IsTokenRestricted(token) && level(token) == 0);
    CHECK(GetTokenInformation(token, 1, data, sizeof data, &n) && ((Entry *)data)->attributes == 0x10);
    CHECK(GetTokenInformation(token, 11, data, sizeof data, &n) && !*(u32 *)data);
    CHECK(!SetTokenInformation(token, 25, &(Entry){&medium, 0x20}, sizeof(Entry)) && GetLastError() == 1314);
    CHECK(CheckTokenMembership(0, &everyone, &member) && !member);
    CHECK(knows_itself(event));
    // An API set contract names a system library, not a file to be read.
    P contract = LoadLibraryExW(L"api-ms-win-core-realtime-l1-1-1.dll", 0, 0x800);
    u64 now = 0;
    P clock = contract ? GetProcAddress(contract, "QueryInterruptTimePrecise") : 0;
    CHECK(clock);
    ((void (__stdcall *)(u64 *))clock)(&now);
    CHECK(now);
    CHECK(GetExitCodeProcess((P)-1, &code));
    CHECK(SetEvent(event));
    ExitProcess(42);
}

// Reads like its user and writes nothing.
static void lowered(u32 parent) {
    u32 step = 200, single = 0;
    P token, file = reading();
    CHECK(file != (P)-1 && CloseHandle(file));
    CHECK(refused(writing()));
    // MAXIMUM_ALLOWED never opens what no single right does, for the parent
    // as for the process itself.
    for (u32 pid = parent; pid; pid = pid == parent ? GetCurrentProcessId() : 0) {
        single = 0;
        for (u32 i = 0; i < 21; ++i) {
            P one = OpenProcess(1u << i, 0, pid);
            if (one) single |= 1u << i, CloseHandle(one);
        }
        P most = OpenProcess(0x2000000, 0, pid);
        CHECK(!most == !single);
        CHECK(pid != parent || !(single & 0xfb));
        if (most) CloseHandle(most);
    }
    P event = OpenEventW(0x100000, 0, name);
    privileges();
    CHECK(event && CloseHandle(event));
    CHECK(!OpenEventW(2, 0, name) && GetLastError() == 5);
    CHECK(OpenProcessToken((P)-1, 0x88, &token) && level(token) == 0x1000 && !IsTokenRestricted(token));
    // What it creates has its own level: it can open that again.
    static const W pipe[] = L"\\\\.\\pipe\\wxe-low-level", low_event[] = L"wxe-low-level-event";
    P server = CreateNamedPipeW(pipe, 0x40080003, 0, 1, 4096, 4096, 5000, 0);
    CHECK(server != (P)-1);
    P client = CreateFileW(pipe, 0x12019b, 0, 0, 3, 0x40100000, 0);
    CHECK(client != (P)-1 && CloseHandle(client) && CloseHandle(server));
    P made = CreateEventW(0, 1, 0, low_event), again = OpenEventW(2, 0, low_event);
    CHECK(made && again && CloseHandle(again));
    // It can lower itself further, but not go back.
    CHECK(SetTokenInformation(token, 25, &(Entry){&untrusted, 0x20}, sizeof(Entry)) && level(token) == 0);
    CHECK(!SetTokenInformation(token, 25, &(Entry){&low, 0x20}, sizeof(Entry)));
    CHECK(!OpenEventW(2, 0, low_event) && GetLastError() == 5 && CloseHandle(made));
    ExitProcess(43);
}

void mainCRTStartup(void) {
    const W *args = GetCommandLineW();
    u32 step = 0, n = 0;
    P own, token, initial, inherited, named, file;
    Child child;
    while (args[n]) ++n;
    path_length = GetModuleFileNameW(0, path, 300);
    *(u32 *)startup = sizeof startup;
    if (n > 18 && args[n - 18] == ' ') {
        u64 v = 0;
        for (u32 i = n - 16; i < n; ++i) v = v << 4 | (args[i] - 'a');
        if (args[n - 17] == 'L') locked(v >> 32, (u32)v);
        if (args[n - 17] == 'l') lowered((u32)v);
        ExitProcess(99);
    }
    struct { u32 length; void *descriptor; int inherit; } share = {sizeof share, 0, 1};
    CHECK((inherited = CreateEventW(&share, 1, 0, 0)) && (named = CreateEventW(0, 1, 0, name)));
    CHECK(OpenProcessToken((P)-1, 0xf01ff, &own) && !IsTokenRestricted(own));

    // The parts of the token a sandbox reads
    u32 part[64], size;
    CHECK(GetTokenInformation(own, 10, part, sizeof part, &size) && size == 56 && part[6] == 1);
    CHECK(GetTokenInformation(own, 6, part, sizeof part, &size) && size == sizeof(P) + 56 && *(u32 **)part == part + A);
    CHECK(part[A + 3] == 0x10000000);
    part[A + 3] = 0x80000000u; // read only for the user
    CHECK(SetTokenInformation(own, 6, part, sizeof(P)));
    CHECK(GetTokenInformation(own, 6, part, sizeof part, &size) && part[A + 3] == 0x80000000u);
    CHECK(GetTokenInformation(own, 30, part, sizeof part, &size) && !part[0]);
    CHECK(GetTokenInformation(own, 31, part, sizeof part, &size) && !*(P *)part);
    if (GetTokenInformation(own, 28, part, sizeof part, &size)) {
        int member = 0;
        CHECK(part[0] == 1 && size == sizeof(P) + sizeof(Entry) + 20 && part[2 * A] == 0xc0000007u && CheckTokenMembership(0, *(void **)(part + A), &member) && member);
    } else {
        CHECK(GetLastError() == 1168);
    }

    // Lists a sandbox builds itself
    CHECK(InitializeAcl(part, 64, 2) && IsValidAcl(part) && !IsValidAcl(0) && GetLastError() == 1336);
    CHECK(AddMandatoryAce(part, 2, 0, 1, &low) && IsValidAcl(part) && part[1] == 1);
    CHECK(part[2] == (0x11u | 20u << 16) && part[3] == 1 && part[6] == 0x1000);
    CHECK(!AddMandatoryAce(part, 2, 0, 1, &nobody) && GetLastError() == 87);
    part[2] = 0x11u | 12u << 16; // too short for its SID
    CHECK(!IsValidAcl(part) && GetLastError() == 1336);
    struct { P multiple; u32 operation, form, type; const void *sid; } trustee = {1, 1, 1, 1, 0};
    BuildTrusteeWithSidW(&trustee, &low);
    CHECK(!trustee.multiple && !trustee.operation && !trustee.form && !trustee.type && trustee.sid == &low);

    // A second handle stands for the same token and never gains a right
    P query, same;
    CHECK(DuplicateHandle((P)-1, own, (P)-1, &query, 8, 0, 0) && query != own);
    CHECK(GetTokenInformation(query, 8, part, sizeof part, &size) && part[0] == 1);
    CHECK(!SetTokenInformation(query, 25, &(Entry){&low, 0x20}, sizeof(Entry)) && GetLastError() == 5);
    CHECK(!DuplicateHandle((P)-1, query, (P)-1, &same, 0xf01ff, 0, 0) && GetLastError() == 5);
    CHECK(CreateRestrictedToken(own, 0, 0, 0, 0, 0, 0, 0, &token));
    CHECK(DuplicateHandle((P)-1, token, (P)-1, &same, 0, 0, 2));
    CHECK(SetTokenInformation(same, 25, &(Entry){&low, 0x20}, sizeof(Entry)) && level(token) == 0x1000);
    CHECK(DuplicateHandle((P)-1, token, (P)-1, &same, 0xf01ff, 0, 1) && !CloseHandle(token) && level(same) == 0x1000);
    CHECK(CloseHandle(query) && CloseHandle(same));
    // The inheritance flag belongs to one handle
    CHECK(DuplicateHandle((P)-1, own, (P)-1, &query, 0, 1, 2) && GetHandleInformation(query, &size) && size == 1);
    CHECK(GetHandleInformation(own, &size) && !size && SetHandleInformation(query, 1, 0));
    CHECK(GetHandleInformation(query, &size) && !size && CloseHandle(query) && !GetHandleInformation(query, &size));

    // Every identity of the user is disabled and none that it has remains.
    u32 storage[128], user[32], length;
    CHECK(GetTokenInformation(own, 2, storage, sizeof storage, &length));
    CHECK(GetTokenInformation(own, 1, user, sizeof user, &length));
    Entry all[8], *groups = (Entry *)(storage + A);
    u32 count = storage[0];
    CHECK(count < 8);
    for (u32 i = 0; i < count; ++i) all[i] = groups[i];
    all[count++] = *(Entry *)user;
    CHECK(CreateRestrictedToken(own, 1, count, all, 0, 0, 1, &(Entry){&nobody, 0}, &token));
    CHECK(SetTokenInformation(token, 25, &(Entry){&untrusted, 0x20}, sizeof(Entry)));
    CHECK(level(token) == 0 && level(own) >= 0x2000);
    CHECK(DuplicateTokenEx(own, 0xf01ff, 0, 2, 2, &initial));
    CHECK(start(token, 4, 'L', inherited, GetCurrentProcessId(), &child));
    CHECK(!OpenThreadToken(child.thread, 8, 1, &file) && GetLastError() == 1008);
    CHECK(SetThreadToken(&child.thread, initial));
    CHECK(OpenThreadToken(child.thread, 8, 1, &file) && level(file) == level(own));
    CHECK(GetTokenInformation(file, 9, part, sizeof part, &size) && part[0] == 2 && CloseHandle(file));
    CHECK(ResumeThread(child.thread) == 1);
    u32 code = finish(child.process);
    if (code != 42) ExitProcess(code);
    CHECK(!WaitForSingleObject(inherited, 0));

    CHECK(CreateRestrictedToken(own, 0, 0, 0, 0, 0, 0, 0, &token));
    CHECK(SetTokenInformation(token, 25, &(Entry){&low, 0x20}, sizeof(Entry)));
    CHECK(start(token, 0, 'l', 0, GetCurrentProcessId(), &child));
    code = finish(child.process);
    if (code != 43) ExitProcess(code);

    // This process keeps its rights.
    file = writing();
    CHECK(file != (P)-1 && CloseHandle(file) && DeleteFileW(fresh));
    CHECK(CloseHandle(token) && CloseHandle(own) && CloseHandle(initial) && CloseHandle(named));
    ExitProcess(0);
}
