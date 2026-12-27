// SPDX-License-Identifier: MIT
// A service of the machine runs as the account of approved installations. It
// can install programs, but it does not reach the rest of anyOS. Use a clean test
// guest. The user of the desktop creates /tmp/wxe-setup-user with mode 600 and
// may start the program with `look`. Then root starts it without an argument.
// With `stays` the service remains and starts with the computer. It and a task of
// the machine with `task` leave a file below C:\Windows\Temp, whose owner shows
// the account.
// Exit code 0 is success, 1 to 40, 170 to 255 and 700 to 955 is a failure of this program or of the look at
// the endpoints, 100 and more name the step of the service.
#include "../../libs/libwxecore/win32/rpc.h"
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
H API OpenSCManagerW(const W *, const W *, U);
H API CreateServiceW(H, const W *, const W *, U, U, U, U, const W *, const W *, U *, const W *, const W *, const W *);
H API OpenServiceW(H, const W *, U);
int API QueryServiceStatus(H, U *);
int API StartServiceW(H, U, const W **);
int API DeleteService(H);
int API StartServiceCtrlDispatcherW(const void *);
H API RegisterServiceCtrlHandlerExW(const W *, U(__stdcall *)(U, U, void *, void *), void *);
int API SetServiceStatus(H, const U *);
long API RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
long API RegSetValueExW(H, const W *, U, U, const void *, U);
long API RegCloseKey(H);
int API AllocateAndInitializeSid(const void *, uint8_t, U, U, U, U, U, U, U, U, void **);
int API CheckTokenMembership(H, void *, int *);
long API RegDeleteKeyW(H, const W *);
H API CreateFileW(const W *, U, U, void *, U, U, H);
int API WriteFile(H, const void *, U, U *, void *);
int API CloseHandle(H);
int API CopyFileW(const W *, const W *, int);
int API DeleteFileW(const W *);
int API CreateDirectoryW(const W *, void *);
int API RemoveDirectoryW(const W *);
U API GetModuleFileNameW(H, W *, U);
U API GetLastError(void);
void API Sleep(U);
__declspec(noreturn) void API ExitProcess(U);
__declspec(dllimport) const W *__stdcall GetCommandLineW(void);
int API SetEnvironmentVariableW(const W *, const W *);
U API GetEnvironmentVariableW(const W *, W *, U);
U API GetCurrentDirectoryW(U, W *);
int API TerminateProcess(H, U);
int API GetExitCodeProcess(H, U *);
int API OpenProcessToken(H, U, H *);
int API CreateRestrictedToken(H, U, U, const void *, U, const void *, U, const void *, H *);
int API CreateProcessAsUserW(H, const W *, W *, void *, void *, int, U, void *, const W *, void *, H *);
int API ImpersonateLoggedOnUser(H);
int API RevertToSelf(void);
int API ConvertStringSecurityDescriptorToSecurityDescriptorW(const W *, U, void **, U *);
int API GetSecurityDescriptorDacl(void *, int *, void **, int *);
U API SetNamedSecurityInfoW(const W *, U, U, const void *, const void *, const void *, const void *);
int API WTSQueryUserToken(U, H *);
U API WTSGetActiveConsoleSessionId(void);
U API RpcServerUseProtseqEpW(const W *, U, const W *, const void *);
U API RpcServerListen(U, U, int);
U API RpcBindingFromStringBindingW(const W *, H *);
U API RpcBindingFree(H *);
U API RpcMgmtIsServerListening(H);
U API RpcServerRegisterIf(RPC_SERVER_INTERFACE *, const void *, void *);
U API RpcServerRegisterIf3(RPC_SERVER_INTERFACE *, const void *, void *, U, U, U, void *, const void *);
U API RpcBindingSetAuthInfoW(H, const W *, U, U, void *, U);
U API RpcImpersonateClient(H);
U API RpcBindingInqAuthClientW(H, void **, W **, U *, U *, U *);
U API RpcRevertToSelf(void);
U API I_RpcSendReceive(RPC_MESSAGE *);
int API OpenThreadToken(H, U, int, H *);
int API SetEvent(H);
int API SetThreadToken(const H *, H);
int API DuplicateTokenEx(H, U, const void *, U, U, H *);
H API CreateThread(const void *, uintptr_t, U(__stdcall *)(void *), void *, U, U *);
int API GetExitCodeThread(H, U *);
int API DuplicateHandle(H, H, H, H *, U, int, U);
int API VirtualProtect(void *, uintptr_t, U, U *);
int API WriteProcessMemory(H, void *, const void *, uintptr_t, uintptr_t *);
__declspec(dllimport) void *__stdcall VirtualAllocEx(H, void *, uintptr_t, U, U);
int API ReadProcessMemory(H, const void *, void *, uintptr_t, uintptr_t *);
uintptr_t API VirtualQueryEx(H, const void *, void *, uintptr_t);
U API NtQueryInformationProcess(H, U, void *, U, U *);
typedef struct { uint16_t length, capacity; const W *buffer; } NAME;
typedef struct { U length; H root; const NAME *name; U flags; void *descriptor, *quality; } OBJECT;
U API NtOpenKey(H *, U, const OBJECT *);
U API NtClose(H);
U API RtlFormatCurrentUserKeyPath(NAME *);
U API CoInitializeEx(void *, U);
U API CoRegisterClassObject(const void *, void *, U, U, U *);
U API CoGetClassObject(const void *, U, void *, const void *, void **);
U API CoGetCallContext(const void *, void **);
U API GetNamedSecurityInfoW(const W *, U, U, void **, void **, void **, void **, void **);
U API GetSecurityInfo(H, U, U, void **, void **, void **, void **, void **);
int API GetTokenInformation(H, U, void *, U, U *);
H API CreateMutexW(void *, int, const W *);
H API OpenMutexW(U, int, const W *);
H API CreateEventW(void *, int, int, const W *);
H API OpenEventW(U, int, const W *);
U API WaitForSingleObject(H, U);
H API OpenProcess(U, int, U);
H API OpenThread(U, int, U);
U API GetCurrentProcessId(void);
U API GetCurrentThreadId(void);
H API CreateFileMappingW(H, void *, U, U, U, const W *);
H API OpenFileMappingW(U, int, const W *);
__declspec(dllimport) void *__stdcall MapViewOfFile(H, U, U, U, H);
int API ConnectNamedPipe(H, void *);
int API ImpersonateNamedPipeClient(H);
H API CreateNamedPipeW(const W *, U, U, U, U, U, U, void *);

static const W name[] = L"WXE.Setup.Account";
static const W folder[] = L"C:\\Program Files\\Common Files\\WXE Setup Test";
static const W image[] = L"C:\\Program Files\\Common Files\\WXE Setup Test\\service.exe";
static const W file[] = L"C:\\Program Files\\Common Files\\WXE Setup Test\\data.txt";
static const W library[] = L"C:\\Windows\\System32\\wxe-setup-test.dll";
enum { MACHINE = 0x80000002u, WRITES = 0x40000000, READS = 0x80000000u, NONE = -1, DONE = 200 };

static const W private[] = L"/tmp/wxe-setup-user";
static int same(const W *a, const W *b) {
    while (*a && (*a | 32) == (*b | 32)) ++a, ++b;
    return *a == *b;
}
static int opens(const W *path, U access, U how) {
    H f = CreateFileW(path, access, 7, 0, how, 0, 0);
    if (f == (H)NONE) return 0;
    U done, ok = access != WRITES || WriteFile(f, "x", 1, &done, 0);
    CloseHandle(f);
    return ok;
}
static int refused(const W *path, U access, U how) {
    return !opens(path, access, how) && GetLastError() == 5;
}
// The error of the first call that fails, with 1, 2 or 3 thousands for creating, writing and deleting
static U stores(U options) {
    H key, machine = (H)(intptr_t)(int)MACHINE;
    // Calls run at the same time. One must not delete the key of another.
    static const W start[] = L"SOFTWARE\\WXE Setup Test ";
    W path[40];
    volatile U n = 0; // The program has no memcpy for the compiler to use.
    for (; start[n]; ++n) path[n] = start[n];
    for (U id = GetCurrentThreadId(); id; id >>= 4) path[n] = L"0123456789abcdef"[id & 15], ++n;
    path[n] = 0;
    U one = 1, error = (U)RegCreateKeyExW(machine, path, 0, 0, options, 0xf003f, 0, &key, 0);
    if (error) return 1000 + error;
    error = (U)RegSetValueExW(key, L"One", 0, 4, &one, 4);
    RegCloseKey(key);
    if (error) return 2000 + error;
    error = (U)RegDeleteKeyW(machine, path);
    return error ? 3000 + error : 0;
}
// An endpoint that everyone may use
static int serves(const W *endpoint) {
    void *open;
    return ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:(A;;GRGWGX;;;WD)", 1, &open, 0) &&
        !RpcServerUseProtseqEpW(L"ncalrpc", 4, endpoint, open);
}
static int found(const W *where) {
    H binding;
    if (RpcBindingFromStringBindingW(where, &binding)) return 0;
    U error = RpcMgmtIsServerListening(binding);
    RpcBindingFree(&binding);
    return !error;
}
#define MACHINE_PORT L"WXE.Setup.Machine"
#define SANDBOX_PORT L"WXE.Setup.Sandbox"
static int machine_found(void) { return found(L"ncalrpc:[WXE.Setup.Machine]"); }
static int sandbox_found(void) { return found(L"ncalrpc:[WXE.Setup.Sandbox]"); }
static int finds_only_the_service(void) { return machine_found() && !sandbox_found(); }

// Names that are global in Windows. Installer and service find each other there.
#define HELD L"Global\\WXE.Setup.Held"
#define PAGE L"Global\\WXE.Setup.Page"
#define REPLY L"Global\\WXE.Setup.Reply"
#define PIPE L"\\\\.\\pipe\\WXE.Setup.Held"
enum { SYNCHRONIZE = 0x100000, WRITE_DAC = 0x40000, MISSING = 2 };
// More instances of a pipe of root: CLOSED_PIPE has no list, READ_PIPE one without
// that right and OPEN_PIPE one with it.
#define CLOSED_PIPE L"\\\\.\\pipe\\WXE.Setup.NoList"
#define READ_PIPE L"\\\\.\\pipe\\WXE.Setup.Read"
#define OPEN_PIPE L"\\\\.\\pipe\\WXE.Setup.Open"
enum { FIRST = 0x80000 };
static int instance(const W *pipe, U flags, const W *rights) {
    struct { U size; void *list; int inherit; } attributes = {3 * sizeof(H), 0, 0};
    if (rights && !ConvertStringSecurityDescriptorToSecurityDescriptorW(rights, 1, &attributes.list, 0)) return 0;
    return CreateNamedPipeW(pipe, 3 | flags, 0, 4, 0, 0, 0, rights ? &attributes : 0) != (H)NONE;
}
static int pipes_of_root(void) {
    return instance(CLOSED_PIPE, FIRST, 0) && instance(READ_PIPE, FIRST, L"D:(A;;0x100003;;;BA)") &&
        instance(OPEN_PIPE, FIRST, L"D:(A;;GA;;;BA)");
}
static int only_allowed_instances(void) {
    static const W *const names[] = {CLOSED_PIPE, READ_PIPE, OPEN_PIPE};
    for (U i = 0; i < 3; ++i)
        if (instance(names[i], FIRST, 0) || GetLastError() != 5) return 0;
    for (U i = 0; i < 2; ++i)
        if (instance(names[i], 0, 0) || GetLastError() != 5) return 0;
    return instance(OPEN_PIPE, 0, 0);
}
// The installer has the mutex.
static int finds_mutex(void) {
    H mutex = OpenMutexW(SYNCHRONIZE, 0, HELD);
    return mutex && WaitForSingleObject(mutex, 0) == 258;
}
static int finds_page(void) { return OpenFileMappingW(4, 0, PAGE) || GetLastError() != MISSING; }
// Memory with a list: LET_IN allows administrators, KEPT_OUT only its creator.
#define LET_IN L"Global\\WXE.Setup.PageForAll"
#define KEPT_OUT L"Global\\WXE.Setup.PageForOne"
#define READ_ONLY L"Global\\WXE.Setup.PageToRead"
#define NO_LIMITS L"Global\\WXE.Setup.PageNullList"
#define OF_A_FILE L"Global\\WXE.Setup.PageOfFile"
enum { QUESTION = 0x2352, REPLIED = 0x5232 };
static U *page_view;
static int gives_pages(void) {
    static const W *const names[] = {LET_IN, KEPT_OUT, READ_ONLY, OF_A_FILE, NO_LIMITS},
                   *const lists[] = {L"D:(A;;GA;;;BA)", L"D:(A;;GA;;;OW)", L"D:(A;;GR;;;BA)", L"D:(A;;GA;;;BA)", L"D:NO_ACCESS_CONTROL"};
    H pages[5];
    for (U i = 0; i < 5; ++i) {
        struct { U size; void *list; int inherit; } attributes = {3 * sizeof(H), 0, 0};
        if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(lists[i], 1, &attributes.list, 0) ||
            !(pages[i] = CreateFileMappingW(i == 3 ? CreateFileW(image, READS, 7, 0, 3, 0, 0) : (H)NONE, &attributes, i == 3 ? 2 : 4, 0, i == 3 ? 0 : 4096, names[i]))) return 0;
    }
    if (!(page_view = MapViewOfFile(pages[0], 6, 0, 0, 0))) return 0;
    *page_view = QUESTION;
    return 1;
}
static int answers_on_page(void) {
    H page = OpenFileMappingW(6, 0, LET_IN);
    U *view = page ? MapViewOfFile(page, 6, 0, 0, 0) : 0;
    if (!view || *view != QUESTION) return 0;
    // Neither side can run code there, and a view for reading stays one.
    U old;
    const U *seen = MapViewOfFile(page, 4, 0, 0, 0);
    if (VirtualProtect(view, 4096, 0x10, &old) || VirtualProtect(view, 4096, 0x20, &old) || VirtualProtect(view, 4096, 0x40, &old)) return 0;
    if (OpenFileMappingW(0x20 | 4, 0, LET_IN)) return 0; // FILE_MAP_EXECUTE
    if (!seen || VirtualProtect((void *)seen, 4096, 4, &old)) return 0;
    H readable = OpenFileMappingW(4, 0, READ_ONLY), more;
    if (!readable || MapViewOfFile(readable, 2, 0, 0, 0) || OpenFileMappingW(2, 0, READ_ONLY) || OpenFileMappingW(WRITE_DAC | 4, 0, READ_ONLY)) return 0;
    if (DuplicateHandle((H)-1, readable, (H)-1, &more, 6, 0, 0) || DuplicateHandle((H)-1, readable, (H)-1, &more, WRITE_DAC | 4, 0, 0)) return 0;
    if (OpenFileMappingW(4, 0, OF_A_FILE) || GetLastError() != MISSING) return 0;
    H free = OpenFileMappingW(6, 0, NO_LIMITS);
    if (!free || !MapViewOfFile(free, 6, 0, 0, 0)) return 0;
    *view = REPLIED;
    return !OpenFileMappingW(4, 0, KEPT_OUT) && GetLastError() == 5;
}
// Each side gives administrators one right and its own user all, and tries to get
// more than that one from the other side.
static int limited(const W *mine) {
    void *list;
    return ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:(A;;0x100000;;;BA)", 1, &list, 0) &&
        CreateEventW((struct { U size; void *list; int inherit; }[]){{3 * sizeof(H), list, 0}}, 1, 1, mine);
}
static int gets_only_that(const W *other) {
    if (!OpenEventW(SYNCHRONIZE, 0, other)) return 0;
    if (OpenEventW(WRITE_DAC, 0, other) || GetLastError() != 5) return 0;
    if (OpenEventW(0x20000, 0, other) || GetLastError() != 5) return 0;
    return !OpenEventW(2, 0, other) && GetLastError() == 5;
}
// Only its creator may use this one.
static int closed(const W *mine) {
    void *list;
    return ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:(A;;GA;;;OW)", 1, &list, 0) &&
        CreateEventW((struct { U size; void *list; int inherit; }[]){{3 * sizeof(H), list, 0}}, 1, 1, mine);
}
static int kept_out(const W *other) { return !OpenEventW(SYNCHRONIZE, 0, other) && GetLastError() == 5; }
#define ROOT_LIMITED L"Global\\WXE.Setup.RootLimited"
#define ROOT_CLOSED L"Global\\WXE.Setup.RootClosed"
#define OWN_LIMITED L"Global\\WXE.Setup.OwnLimited"
#define OWN_CLOSED L"Global\\WXE.Setup.OwnClosed"
#define LOW L"Global\\WXE.Setup.Low"
#define ROOT_LOW L"Global\\WXE.Setup.RootLow"
#define ROOT_ASKED L"Global\\WXE.Setup.RootAsked"
#define ANSWER L"\\\\.\\pipe\\WXE.Setup.Answer"
static int finds_nothing(void) {
    if (OpenMutexW(SYNCHRONIZE, 0, HELD) || GetLastError() != MISSING) return 0;
    if (OpenFileMappingW(4, 0, LET_IN) || GetLastError() != MISSING) return 0;
    if (OpenFileMappingW(4, 0, PAGE) || GetLastError() != MISSING) return 0;
    return CreateFileW(PIPE, READS | WRITES, 0, 0, 3, 0, 0) == (H)NONE && GetLastError() == MISSING;
}

// Root closes a file and a folder for others. The service can still update them.
#define SHUT L"C:\\ProgramData\\WXE Setup Test"
#define SHUT_FILE SHUT L"\\file.txt"
#define SHUT_INNER SHUT L"\\inner"
static int shuts(const W *path) {
    void *list, *rules;
    int present, inferred;
    return ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1200a9;;;WD)", 1, &list, 0) &&
        GetSecurityDescriptorDacl(list, &present, &rules, &inferred) && !SetNamedSecurityInfoW(path, 1, 0x80000004, 0, 0, rules, 0);
}
static int shuts_folders(void) {
    CreateDirectoryW(SHUT, 0);
    CreateDirectoryW(SHUT_INNER, 0);
    return opens(SHUT_FILE, WRITES, 2) && shuts(SHUT_FILE) && shuts(SHUT_INNER);
}
static int updates_shut_ones(void) {
    return opens(SHUT_FILE, WRITES, 3) && opens(SHUT_INNER L"\\new.txt", WRITES, 2) && DeleteFileW(SHUT_INNER L"\\new.txt");
}
static int shut_for_others(void) {
    return opens(SHUT_FILE, READS, 3) && refused(SHUT_FILE, WRITES, 3) && !opens(SHUT_INNER L"\\user.txt", WRITES, 2);
}
static void removes_shut_ones(void) {
    DeleteFileW(SHUT_FILE);
    RemoveDirectoryW(SHUT_INNER);
    RemoveDirectoryW(SHUT);
}
static int installer_names(void) {
    if (!CreateMutexW(0, 1, HELD) || GetLastError() == 183 || !CreateEventW(0, 1, 1, L"WXE.Setup.Own")) return 0;
    if (!CreateFileMappingW((H)NONE, 0, 4, 0, 4096, PAGE)) return 0;
    return gives_pages() && shuts_folders() && pipes_of_root() && limited(ROOT_LIMITED) && closed(ROOT_CLOSED) && CreateNamedPipeW(PIPE, 3, 0, 1, 0, 0, 0, 0) != (H)NONE;
}
// Root opens a pipe of the service. The service does not become root by that.
static int stays_itself(void) {
    H pipe = CreateNamedPipeW(ANSWER, 3, 0, 1, 0, 0, 0, 0);
    if (pipe == (H)NONE || (!ConnectNamedPipe(pipe, 0) && GetLastError() != 535)) return 0;
    int became = ImpersonateNamedPipeClient(pipe), reads = opens(L"/System/users/directory/wxe.secret", READS, 3);
    int writes = opens(L"/System/etc/wxe-setup-test", WRITES, 2);
    RevertToSelf();
    return !became && !reads && !writes;
}
// The threads of a user find nothing of the machine.
static int finds_nothing_for_a_user(void) {
    H user;
    if (!WTSQueryUserToken(WTSGetActiveConsoleSessionId(), &user)) return 0;
    if (!ImpersonateLoggedOnUser(user)) return GetLastError() != 0;
    int nothing = finds_nothing();
    RevertToSelf();
    return nothing;
}

static H low_program;
static H starts(H token, W *line) {
    U startup[26] = {sizeof(H) == 8 ? 104 : 68};
    H process[4];
    if (!CreateProcessAsUserW(token, image, line, 0, 0, 0, 0, 0, 0, startup, process)) return 0;
    return process[0];
}
#include "windows_setup_pages.h"
// What the service sees of a caller. NAMES: the token says who it is. The others
// say what the thread cannot do meanwhile, BACK that it can do it afterwards.
enum { NAMES = 1, NO_FILE = 2, NO_KEY = 4, NO_SECRET = 8, NO_NAME = 16, BACK = 32,
       ONLY_LOOKS = 64, NEW_THREAD = 128, ALL = 255, OF_ROOT = ALL - NO_FILE - NO_KEY - NO_NAME, KEEPS = 0x10000, PLAIN = 0x20000, TOKEN = 0x40000, NAMED = 0x50000, HOLDER = 0x30000,
       STRAY = 0x60000, ORPHANS = 0x70000,
       PARK = 0x80000, PARKED = 0x90000, LEAVE = 0xa0000, LATER = 0xb0000, WAS_LATER = 0xc0000, AGAIN = 0xd0000,
       WHO = 0xe0000, OFFERS = 0xf0000,
       READS_CALLER = 0x1000000, BETWEEN = 0x2000000,
       LEAVES = 0x4000000, BOXED = 0x8000000, LENDS = 0x10000000, HOLDS = 0x20000000, CALLER = 0x40000000 };
// The token of the caller is good for looking at it, nothing else.
static int only_looks(void) {
    static W line[] = L"service.exe task";
    H token, more;
    if (!OpenThreadToken((H)-2, 15, 1, &token)) return 0;
    for (U level = 2; level <= 3; ++level)
        if (DuplicateTokenEx(token, 15, 0, level, 1, &more)) return 0;
    return !starts(token, line);
}
// A thread that starts meanwhile belongs to the process, not to the caller.
static U __stdcall second(void *unused) {
    H token;
    (void)unused;
    return OpenThreadToken((H)-2, 8, 1, &token) || opens(L"/System/users/directory/wxe.secret", READS, 3) ||
        opens(L"/System/etc/wxe-setup-test", WRITES, 2) ? 2 : 1;
}
static int new_thread(void) {
    U code = 0;
    H thread = CreateThread(0, 0, second, 0, 0, 0);
    return thread && !WaitForSingleObject(thread, 20000) && GetExitCodeThread(thread, &code) && code == 1;
}
// A service may wait for the end of its caller and see that it runs, whoever that
// is. It does not get to its data and cannot end it.
static int only_waits(U pid) {
    H caller = OpenProcess(SYNCHRONIZE, 0, pid);
    U code;
    if (!caller || WaitForSingleObject(caller, 0) != 258) return 0;
    if (GetExitCodeProcess(caller, &code)) return 0;
    // What services ask with, also in one step
    if (!(caller = OpenProcess(SYNCHRONIZE | 0x400, 0, pid)) || !GetExitCodeProcess(caller, &code) || code != 259) return 0;
    if (TerminateProcess(caller, 1)) return 0;
    // Neither its command line nor its memory, and no copy of the handle has more.
    static uintptr_t space[512];
    uintptr_t bytes;
    H more;
    if (!NtQueryInformationProcess(caller, 60, space, sizeof space, &code)) return 0;
    if (ReadProcessMemory(caller, (void *)0x400000, space, 4, &bytes) || GetLastError() != 5) return 0;
    if (VirtualQueryEx(caller, (void *)0x400000, space, 64) || GetLastError() != 5) return 0;
    for (U right = 1; right < 0x100000; right <<= 1)
        if (right != 0x1000 && DuplicateHandle((H)-1, caller, (H)-1, &more, right, 0, 0)) return 0;
    if (DuplicateHandle((H)-1, caller, (H)-1, &more, 0x1fffff, 0, 0) || !DuplicateHandle((H)-1, caller, (H)-1, &more, 0, 0, 2)) return 0;
    if (TerminateProcess(more, 1) || ReadProcessMemory(more, (void *)0x400000, space, 4, &bytes)) return 0;
    for (U bit = 0; bit < 20; ++bit)
        if (bit != 4 && bit != 10 && bit != 12 && // 4: see `reads_caller`
             (OpenProcess(SYNCHRONIZE | 1u << bit, 0, pid) || GetLastError() != 5)) return 0;
    // MAXIMUM_ALLOWED gives the two rights from above and no other, and does
    // not help a request that is refused without it.
    H most = OpenProcess(0x02000000, 0, pid);
    if (!most || WaitForSingleObject(most, 0) != 258 || !GetExitCodeProcess(most, &code) || code != 259) return 0;
    if (TerminateProcess(most, 1) || GetLastError() != 5) return 0;
    if (ReadProcessMemory(most, (void *)0x400000, space, 4, &bytes) || GetLastError() != 5) return 0;
    for (U right = 1; right < 0x100000; right <<= 1)
        if (right != 0x1000 && DuplicateHandle((H)-1, most, (H)-1, &more, right, 0, 0)) return 0;
    for (U bit = 0; bit < 20; ++bit)
        if (bit != 4 && bit != 10 && bit != 12 &&
            (OpenProcess(0x02000000 | 1u << bit, 0, pid) || GetLastError() != 5)) return 0;
    return !OpenThread(SYNCHRONIZE, 0, pid);
}
// The caller ends during its call. Until this thread reverts it has no rights at
// all, then those of the service again. HOLDER asks for the result, 1 is good.
static volatile U held;
// The service takes the token of the program that calls and gives it to its
// thread. ORDINARY callers lend their own rights, root only its name.
static U token_user(H token) {
    U bytes, text[16];
    if (!GetTokenInformation(token, 1, text, sizeof text, &bytes)) return (U)-1;
    return (*(U **)text)[3];
}
// Services take a token with a limit for one of a sandbox.
static int limited_token(H token) {
    U bytes, has = 2;
    return !GetTokenInformation(token, 21, &has, 4, &bytes) || has;
}
static int nothing_of_root(void) {
    return !opens(L"/System/users/directory/wxe.secret", READS, 3) && !opens(L"/System/etc/wxe-setup-test", WRITES, 2);
}
static int nothing_of_service(void) {
    return stores(0) && !opens(L"C:\\Windows\\System32\\wxe-setup-call.dll", WRITES, 2) && !OpenMutexW(SYNCHRONIZE, 0, HELD);
}
// This call comes from a sandbox that may not read the file of its user. With the
// token of a program outside the service still gets no more than the caller has.
static U boxed(U pid) {
    H caller = OpenProcess(0x1000, 0, pid), token, impersonation, more;
    if (sizeof(H) == 4) return 1;
    if (!caller || !OpenProcessToken(caller, 15, &token) || !DuplicateTokenEx(token, 14, 0, 2, 2, &impersonation)) return 2;
    if (!SetThreadToken(0, impersonation)) return 3;
    const int reads = opens(private, READS, 3) || !OpenThreadToken((H)-2, 8, 1, &more) || !limited_token(more);
    // Not even now can it start a program with the token.
    static W line[] = L"service.exe task";
    const int primary = DuplicateTokenEx(token, 15, 0, 2, 1, &more), started = starts(token, line) != 0;
    RevertToSelf();
    return reads ? 4 : primary || started ? 5 : DuplicateTokenEx(token, 15, 0, 2, 1, &more) || starts(token, line) ? 6 : 1;
}
// A thread that still has the token when the call is over, and waits then
static volatile U stray;
static U __stdcall strays(void *token) {
    if (!SetThreadToken(0, (H)token) || !opens(private, READS, 3)) return stray = 2;
    stray = 3;
    Sleep(1500);
    if (opens(private, READS, 3) || !stores(0)) return stray = 4;
    return stray = RevertToSelf() && !stores(0) ? 1 : 5;
}
static U leaves_a_thread(U pid) {
    H caller = OpenProcess(0x1000, 0, pid), token, impersonation;
    if (sizeof(H) == 4) return stray = 1;
    if (!caller || !OpenProcessToken(caller, 10, &token) || !DuplicateTokenEx(token, 14, 0, 2, 2, &impersonation)) return 2;
    CreateThread(0, 0, strays, (void *)impersonation, 0, 0);
    for (U i = 0; i < 500 && !stray; ++i) Sleep(10);
    return stray == 3 ? 1 : 3;
}
// Two calls of one user are open, one of them from a sandbox. A thread that
// answers neither must not get the rights of one, as it could be the wrong one.
static volatile U parked;
static U parks(void) {
    parked = 1;
    for (U i = 0; i < 6000 && parked == 1; ++i) Sleep(10);
    return parked == 2;
}
// What a service of an installation does with a caller: It looks at keys by their
// native names and at who may do what. 0 is good.
static U native_key(const NAME *path) {
    const OBJECT what = {sizeof what, 0, path, 0x40, 0, 0};
    H key;
    const U status = NtOpenKey(&key, 0x20019, &what);
    if (!status) NtClose(key);
    return status;
}
static U looks_around(void) {
    static const W machine[] = L"\\Registry\\Machine\\Software";
    const NAME software = {sizeof machine - 2, sizeof machine, machine};
    NAME own = {0};
    void *owner, *list, *descriptor;
    if (native_key(&software)) return 1;
    if (RtlFormatCurrentUserKeyPath(&own) || native_key(&own)) return 2;
    if (GetNamedSecurityInfoW(L"MACHINE\\SOFTWARE", 4, 5, &owner, 0, &list, 0, &descriptor)) return 3;
    if (GetNamedSecurityInfoW(image, 1, 5, &owner, 0, &list, 0, &descriptor)) return 4;
    return GetSecurityInfo((H)-1, 6, 5, &owner, 0, &list, 0, &descriptor) ? 5 : 0;
}
static H borrowed; // the token, for a time without a call
static U __stdcall takes_token(void *token) {
    return SetThreadToken(0, (H)token) || ImpersonateLoggedOnUser((H)token) ? 2 : 1;
}
static U with_token(U pid) {
    if (sizeof(H) == 4) return 1; // Threads of 32-bit programs cannot do this yet.
    H caller = OpenProcess(0x1000, 0, pid), token, impersonation, now;
    if (!caller || !OpenProcessToken(caller, 10, &token) || !DuplicateTokenEx(token, 14, 0, 2, 2, &impersonation)) return 2;
    const U uid = token_user(token);
    for (U way = 0; way < 2; ++way) {
        if (!(way ? ImpersonateLoggedOnUser(token) : SetThreadToken(0, impersonation))) return 3 + way;
        if (!OpenThreadToken((H)-2, 8, 1, &now) || token_user(now) != uid || limited_token(now)) return 5;
        if (!nothing_of_root() || (uid ? !nothing_of_service() : stores(0))) return 6;
        if (opens(private, READS, 3) != (uid != 0)) return 7; // a file of the user
        const U around = looks_around();
        if (around) return 10 + around;
        if (!OpenProcess(0x1000, 0, pid) || OpenProcess(SYNCHRONIZE | 1, 0, pid)) return 8;
        if (!RevertToSelf() || stores(0) || OpenThreadToken((H)-2, 8, 1, &now)) return 9;
    }
    borrowed = impersonation;
    return 1;
}
// Root only gives its name, so a service may use that after the call as well.
static volatile U later;
// The service may read the program that calls it, for as long as that waits for
// the answer. It gets no right to change it.
static volatile U reader_of;
static uintptr_t read_at;
static H readers[3];
static U reads_caller(U pid) {
    static volatile uint16_t mark;
    uintptr_t info[6], base = 0, bytes;
    U size;
    H caller = OpenProcess(0x438, 0, pid);
    if (sizeof(H) == 4) return 1;
    if (!caller) return 2;
    // Copies are bound to the call as well.
    readers[0] = caller;
    if (!DuplicateHandle((H)-1, caller, (H)-1, &readers[1], 0, 0, 2) || !DuplicateHandle((H)-1, caller, (H)-1, &readers[2], 0x10, 0, 0)) return 9;
    if (NtQueryInformationProcess(caller, 0, info, sizeof info, &size)) return 3;
    if (!ReadProcessMemory(caller, (void *)(info[1] + 0x10), &base, 8, &bytes)) return 4;
    if (!ReadProcessMemory(caller, (void *)base, (void *)&mark, 2, &bytes) || mark != 0x5a4d) return 5;
    for (U i = 0; i < 3; ++i)
        if (!ReadProcessMemory(readers[i], (void *)base, (void *)&mark, 2, &bytes)) return 5;
    read_at = base;
    reader_of = pid;
    if (WriteProcessMemory(caller, (void *)(info[1] + 0x10), &base, 8, &bytes) || GetLastError() != 5) return 6;
    if (VirtualAllocEx(caller, 0, 4096, 0x3000, 4) || TerminateProcess(caller, 1)) return 7;
    return OpenProcess(0x28, 0, pid) || OpenProcess(0x43a, 0, pid) || OpenProcess(0x1fffff, 0, pid) ? 8 : 1;
}
// The same program when it does not call. 3 if it is gone.
static U reads_again(void) {
    if (!reader_of || !OpenProcess(SYNCHRONIZE, 0, reader_of)) return 3;
    uintptr_t bytes;
    uint16_t mark;
    for (U i = 0; i < 3; ++i)
        if (ReadProcessMemory(readers[i], (void *)read_at, &mark, 2, &bytes) || GetLastError() != 5) return 2;
    // The rest of the handle is still good.
    if (WaitForSingleObject(readers[0], 0) != 258) return 3;
    return OpenProcess(0x410, 0, reader_of) || OpenProcess(0x438, 0, reader_of) ? 2 : 1;
}
// Others see the account of the service, also while its thread names root.
static U whose(H token) {
    H own;
    const U uid = OpenProcessToken((H)-1, 8, &own) ? token_user(own) : 0;
    return uid && uid != (U)-1 && token_user(token) == uid ? 1 : 2;
}
static U who_calls(H binding) {
    const W *user = 0;
    H token;
    if (RpcBindingInqAuthClientW(binding, (void **)&user, 0, 0, 0, 0) || !user || same(user, L"root")) return 3;
    if (RpcImpersonateClient(0) || !OpenThreadToken((H)-2, 8, 1, &token)) return 4;
    const U result = whose(token);
    RpcRevertToSelf();
    return result;
}
#define WHO_PIPE L"\\\\.\\pipe\\WXE.Setup.Who"
static U __stdcall who_connects(void *pipe) {
    H token;
    if (!ConnectNamedPipe((H)pipe, 0) && GetLastError() != 535) return 3;
    if (!ImpersonateNamedPipeClient((H)pipe) || !OpenThreadToken((H)-2, 8, 1, &token)) return 4;
    const U result = whose(token);
    RevertToSelf();
    return result;
}
// The same through COM, with a second process of the service as the server.
typedef struct { const H *vt; } OBJ;
static const uint8_t com_class[16] = {0xb0, 0x57, 0x1e, 0x7c, 3, 0, 0x2d, 0x4b, 0x9a, 0x3f, 1, 2, 3, 4, 5, 9};
static const uint8_t factory_id[16] = {1, [8] = 0xc0, [15] = 0x46}, unknown_id[16] = {[8] = 0xc0, [15] = 0x46};
static const uint8_t security_id[16] = {0x3e, 1, [8] = 0xc0, [15] = 0x46};
enum { SEEN = 0x80040200u }; // an error of the class, so the caller gets no object
static U __stdcall com_query(OBJ *o, const uint8_t *id, OBJ **out) {
    int factory = 1, unknown = 1;
    for (int i = 0; i < 16; ++i) factory &= id[i] == factory_id[i], unknown &= id[i] == unknown_id[i];
    *out = factory || unknown ? o : 0;
    return *out ? 0 : 0x80004002u;
}
static U __stdcall com_count(OBJ *o) { return (void)o, 2; }
static U __stdcall com_make(OBJ *o, void *outer, const void *id, void **out) {
    (void)o, (void)outer, (void)id;
    OBJ *call;
    H token;
    *out = 0;
    if (CoGetCallContext(security_id, (void **)&call)) return SEEN + 3;
    if (((U(__stdcall *)(void *))call->vt[4])(call) || !OpenThreadToken((H)-2, 8, 1, &token)) return SEEN + 4;
    const U result = whose(token);
    ((U(__stdcall *)(void *))call->vt[5])(call);
    return SEEN + result;
}
static U __stdcall com_lock(OBJ *o, int on) { return (void)o, (void)on, 0; }
static const H com_methods[] = {(H)com_query, (H)com_count, (H)com_count, (H)com_make, (H)com_lock};
static void com_server(void) {
    static OBJ object = {com_methods};
    U cookie;
    if (CoInitializeEx(0, 0) || CoRegisterClassObject(com_class, &object, 4, 1, &cookie)) ExitProcess(1);
    Sleep(20000);
    ExitProcess(0);
}
static U com_sees(void) {
    OBJ *factory, *object;
    U error = 0x80040154u;
    if (CoInitializeEx(0, 0)) return 5;
    for (int i = 0; i < 100 && error == 0x80040154u; ++i, Sleep(100)) error = CoGetClassObject(com_class, 4, 0, factory_id, (void **)&factory);
    if (error) return 6;
    return ((U(__stdcall *)(void *, void *, const void *, void **))factory->vt[3])(factory, 0, unknown_id, (void **)&object) - SEEN;
}
static U asks(U uid);
static U __stdcall names_later(void *token) {
    H now;
    U code = 0;
    const H pipe = CreateNamedPipeW(WHO_PIPE, 3, 0, 1, 0, 0, 0, 0);
    const H server = CreateThread(0, 0, who_connects, (void *)pipe, 0, 0);
    static W com[] = L"service.exe com";
    H own;
    if (!OpenProcessToken((H)-1, 0xf01ff, &own) || !starts(own, com)) return later = 9;
    Sleep(1000); // the call is over
    if (!SetThreadToken(0, (H)token)) return later = 2;
    if (!OpenThreadToken((H)-2, 8, 1, &now) || token_user(now)) return later = 3;
    if (!nothing_of_root() || opens(private, READS, 3) || stores(0)) return later = 4;
    if (asks(WHO) != 1) return later = 6;
    if (CreateFileW(WHO_PIPE, READS | WRITES, 0, 0, 3, 0, 0) == (H)NONE) return later = 7;
    if (WaitForSingleObject(server, 20000) || !GetExitCodeThread(server, &code) || code != 1) return later = 8;
    if (com_sees() != 1) return later = 10;
    // Programs of anyOS see the owner of this file, `ls -l` shows the account.
    if (!opens(L"C:\\Windows\\Temp\\wxe-setup-named", WRITES, 2)) return later = 11;
    return later = RevertToSelf() && !stores(0) ? 1 : 5;
}
static U starts_later(void) {
    later = sizeof(H) == 4;
    return sizeof(H) == 4 || CreateThread(0, 0, names_later, (void *)borrowed, 0, 0);
}
// Without a call of the user the same token is worth nothing. This call is
// one of another user, `uid`.
static U another_thread(H token) {
    U code = 0;
    H thread = token ? CreateThread(0, 0, takes_token, (void *)token, 0, 0) : 0;
    return thread && !WaitForSingleObject(thread, 20000) && GetExitCodeThread(thread, &code) ? code : 3;
}
static U between_calls(U pid) {
    if (sizeof(H) == 4) return parked == 1 ? 1 : 2; // as in `with_token`
    H caller = OpenProcess(0x1000, 0, pid), token, impersonation;
    if (!caller || !OpenProcessToken(caller, 10, &token) || !DuplicateTokenEx(token, 14, 0, 2, 2, &impersonation)) return 4;
    return another_thread(impersonation);
}
static U names_root(H binding) {
    const W *user = 0;
    return !RpcBindingInqAuthClientW(binding, (void **)&user, 0, 0, 0, 0) && user && same(user, L"root") && !stores(0) ? 1 : 2;
}
static U holds(U pid) {
    H caller = OpenProcess(SYNCHRONIZE, 0, pid);
    if (!caller || RpcImpersonateClient(0)) return held = 2;
    held = 3;
    if (WaitForSingleObject(caller, 20000)) return held = 4;
    Sleep(200);
    if (!stores(0) || opens(L"/System/users/directory/wxe.secret", READS, 3) || opens(L"C:\\Windows\\System32\\wxe-setup-call.dll", WRITES, 2))
        return held = 5;
    RpcRevertToSelf();
    return held = stores(0) ? 6 : 1;
}
static U offers_more(void);
static U answer(H binding, U uid) {
    if (uid == HOLDER) return held;
    if (uid == NAMED) return names_root(binding);
    if (uid == TOKEN) return another_thread(borrowed);
    if (uid == STRAY) return stray;
    if (uid - ORPHANS < 3) return uses_orphan(uid - ORPHANS);
    if (uid == PARK) return parks();
    if (uid == PARKED) return parked;
    if (uid == LEAVE) return parked = 2;
    if (uid == LATER) return starts_later();
    if (uid == WAS_LATER) return later;
    if (uid == AGAIN) return reads_again();
    if (uid == WHO) return who_calls(binding);
    if (uid == OFFERS) return offers_more();
    if (uid & READS_CALLER && uid < BETWEEN) return reads_caller(uid & ~READS_CALLER);
    if (uid & BETWEEN) return between_calls(uid & ~BETWEEN);
    if (uid & BOXED) return boxed(uid & ~BOXED);
    if (uid & LEAVES) return leaves_a_thread(uid & ~LEAVES);
    if (uid & LENDS) return with_token(uid & ~LENDS);
    if (uid & HOLDS) return holds(uid & ~HOLDS);
    // This call does not revert. The next one must not notice it.
    H acting;
    if (uid == KEEPS) return !RpcImpersonateClient(0) && OpenThreadToken((H)-2, 8, 1, &acting);
    if (uid == PLAIN) return !OpenThreadToken((H)-2, 8, 1, &acting) && !stores(0);
    if (uid & CALLER) return only_waits(uid & ~CALLER);
    U found = 0, bytes, token_user[16];
    H token;
    if (RpcImpersonateClient(0)) return 0;
    if (OpenThreadToken((H)-2, 8, 1, &token)) {
        if (GetTokenInformation(token, 1, token_user, sizeof token_user, &bytes)) {
            const U *sid = *(U **)token_user; // S-1-22-1-uid
            if (sid[0] == 0x201 && sid[1] == 22u << 24 && sid[2] == 1 && sid[3] == uid) found |= NAMES;
        }
        CloseHandle(token);
    }
    // Twice is the same as once.
    if (RpcImpersonateClient(0)) return 0;
    if (only_looks()) found |= ONLY_LOOKS;
    if (new_thread()) found |= NEW_THREAD;
    if (!opens(L"C:\\Windows\\System32\\wxe-setup-call.dll", WRITES, 2)) found |= NO_FILE;
    if (stores(0)) found |= NO_KEY;
    if (!opens(L"/System/users/directory/wxe.secret", READS, 3) && !opens(L"/System/etc/wxe-setup-test", WRITES, 2)) found |= NO_SECRET;
    if (!OpenMutexW(SYNCHRONIZE, 0, HELD)) found |= NO_NAME;
    if (RpcRevertToSelf()) return 0;
    return stores(0) ? found : found | BACK;
}
static void __stdcall dispatch(RPC_MESSAGE *m) {
    U uid = *(U *)m->Buffer;
    if (!I_RpcGetBuffer(m)) *(U *)m->Buffer = answer(m->Handle, uid);
}
static RPC_DISPATCH_FUNCTION functions[] = {dispatch};
static RPC_DISPATCH_TABLE table = {1, functions, 0};
static RPC_SERVER_INTERFACE spec = {
    sizeof(RPC_SERVER_INTERFACE),
    {{0x62, 0x0d, 0x1a, 0x57, 0x0c, 0x3e, 0x4b, 0x4f, 0x9c, 0x10, 0x2b, 0x5d, 0x61, 0x77, 0x08, 0xa1}, 1, 0},
    {{0x04, 0x5d, 0x88, 0x8a, 0xeb, 0x1c, 0xc9, 0x11, 0x9f, 0xe8, 0x08, 0x00, 0x2b, 0x10, 0x48, 0x60}, 2, 0},
    &table, 0, 0, 0, 0, 0};
// A second part, which the service offers only when somebody asks for it. It does
// so as that caller, but the part belongs to the service: others can use it.
static RPC_SERVER_INTERFACE more = {
    sizeof(RPC_SERVER_INTERFACE),
    {{0x62, 0x0d, 0x1a, 0x57, 0x0c, 0x3e, 0x4b, 0x4f, 0x9c, 0x10, 0x2b, 0x5d, 0x61, 0x77, 0x08, 0xa2}, 1, 0},
    {{0x04, 0x5d, 0x88, 0x8a, 0xeb, 0x1c, 0xc9, 0x11, 0x9f, 0xe8, 0x08, 0x00, 0x2b, 0x10, 0x48, 0x60}, 2, 0},
    &table, 0, 0, 0, 0, 0};
static U offers_more(void) {
    void *open;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:(A;;GRGWGX;;;WD)", 1, &open, 0)) return 2;
    if (RpcImpersonateClient(0)) return 3;
    const U error = RpcServerRegisterIf3(&more, 0, 0, 0, 0, 0, 0, open);
    RpcRevertToSelf();
    return error ? 4 : 1;
}
static U asks_part(RPC_SERVER_INTERFACE *part, U uid) {
    H binding;
    U got = 0;
    if (RpcBindingFromStringBindingW(L"ncalrpc:[WXE.Setup.Machine]", &binding)) return 0;
    if (!RpcBindingSetAuthInfoW(binding, L"NT AUTHORITY\\SYSTEM", 6, 10, 0, 0)) {
        RPC_MESSAGE m = {0};
        m.Handle = binding, m.BufferLength = 4, m.RpcInterfaceInformation = part, m.DataRepresentation = 0x10;
        if (!I_RpcGetBuffer(&m)) {
            *(U *)m.Buffer = uid;
            if (!I_RpcSendReceive(&m)) got = *(U *)m.Buffer;
            I_RpcFreeBuffer(&m);
        }
    }
    RpcBindingFree(&binding);
    return got;
}
static U asks(U uid) { return asks_part(&spec, uid); }
// What the program of an ordinary user asks the service
static U user_tests(void) {
    U got = asks(OFFERS);
    if (got != 1) return 60 + got;
    if (asks_part(&more, PLAIN) != 1) return 26;
    got = asks(LENDS | GetCurrentProcessId());
    if (got != 1) return 180 + got;
    if ((got = asks(LEAVES | GetCurrentProcessId())) != 1) return 200 + got;
    U state = 3;
    for (U i = 0; i < 1000 && (state = asks(STRAY)) == 3; ++i) Sleep(10);
    if (state != 1) return 210 + state;
#ifdef _WIN64
    if ((got = asks(READS_CALLER | GetCurrentProcessId())) != 1) return 170 + got;
    // A sandbox without the identity of its user
    static W line[] = L"service.exe boxed 00000000";
    struct { void *sid; U attributes; } user;
    static W parks_line[] = L"service.exe parks";
    H own, inside, limited;
    U bytes, text[16], code = 259, pid = GetCurrentProcessId();
    for (U i = 0; i < 8; ++i) line[25 - i] = L"0123456789abcdef"[pid >> 4 * i & 15];
    if (!OpenProcessToken((H)-1, 0xf01ff, &own) || !GetTokenInformation(own, 1, text, sizeof text, &bytes)) return 22;
    user.sid = *(void **)text, user.attributes = 0;
    if (!CreateRestrictedToken(own, 0, 1, &user, 0, 0, 0, 0, &limited) || !(inside = starts(limited, line))) return 23;
    for (U i = 0; i < 2000 && GetExitCodeProcess(inside, &code) && code == 259; ++i) Sleep(10);
    if (code != 1) return 30 + code;
    code = 259;
    if (!(inside = starts(limited, parks_line))) return 24;
    for (U i = 0; i < 1000 && asks(PARKED) != 1; ++i) Sleep(10);
    if ((got = asks(BETWEEN | pid)) != 1) return 220 + got;
    if (asks(LEAVE) != 2 || WaitForSingleObject(inside, 20000) || !GetExitCodeProcess(inside, &code) || code != 1) return 25;
    // With only one of them it works, so the other one was the reason.
    if ((got = asks(BETWEEN | pid)) != 2) return 230 + got;
#endif
    return 0;
}

static int ends_in_its_call(void) {
    static W line[] = L"service.exe holds";
    H own, child;
    U state = 0;
    if (!OpenProcessToken((H)-1, 0xf01ff, &own) || !(child = starts(own, line))) return 0;
    for (U i = 0; i < 500 && (state = asks(HOLDER)) != 3; ++i) Sleep(10);
    if (state != 3 || !TerminateProcess(child, 0)) return 0;
    for (U i = 0; i < 500 && (state = asks(HOLDER)) == 3; ++i) Sleep(10);
    return state == 1;
}
// Memory of a program that is gone. 0 is success.
static U outlives_its_maker(void) {
    static W makes[] = L"service.exe orphan", asks_for_more[] = L"service.exe stranger";
    H own, maker, stranger;
    U code = 259;
    if (!OpenProcessToken((H)-1, 0xf01ff, &own) || !(maker = starts(own, makes)) || !appears(ORPHAN_MADE)) return 1;
    if (asks(ORPHANS) != 1) return 2;
    if (!TerminateProcess(maker, 0) || WaitForSingleObject(maker, 20000)) return 3;
    CloseHandle(maker);
    if (!(stranger = starts(own, asks_for_more)) || !appears(STRANGER_MADE)) return 4;
    if (asks(ORPHANS + 1) != 1) return 5;
    SetEvent(OpenEventW(2, 0, STRANGER_ENDS));
    if (WaitForSingleObject(stranger, 60000) || !GetExitCodeProcess(stranger, &code) || code != 1) return 6;
    CloseHandle(stranger);
    Sleep(1000); // until its own memory is free
    const U before = free_megabytes();
    if (asks(ORPHANS + 2) != 1) return 7;
    // Something else may need a little meanwhile.
    for (U i = 0; i < 500; ++i, Sleep(10))
        if (free_megabytes() >= before + ORPHAN_BYTES / (1 << 20) - 16) return OpenFileMappingW(4, 0, ORPHAN) ? 9 : 0;
    return 8;
}
static U ends(H service, int looks) {
    int answered = !looks;
    U status[7], result = 0;
    for (U i = 0; i < 1200; ++i) {
        if (!QueryServiceStatus(service, status)) return 90;
        if (!answered) answered = CreateFileW(ANSWER, READS | WRITES, 0, 0, 3, 0, 0) != (H)NONE;
        // A stopped service can be gone before its last status was read.
        if (status[3]) result = status[3];
        if (looks && result == DONE) {
            if (!finds_only_the_service()) result = 7;
            if (!OpenEventW(SYNCHRONIZE, 0, REPLY) || !gets_only_that(OWN_LIMITED) || !kept_out(OWN_CLOSED) ||
                OpenMutexW(SYNCHRONIZE, 0, LOW)) result = 10;
            U seen = asks(0);
            DeleteFileW(L"C:\\Windows\\System32\\wxe-setup-call.dll");
            if (seen != OF_ROOT) result = 700 + seen;
            if (sizeof(H) == 8 && asks(READS_CALLER | GetCurrentProcessId()) != 2) result = 20;
            // What the program of the user allowed during its call
            U again = 2;
            for (U i = 0; i < 100 && (again = asks(AGAIN)) == 2; ++i) Sleep(20); // it can be in another call
            if (again == 2) result = 21;
            if (asks(CALLER | GetCurrentProcessId()) != 1) result = 13;
            if (!ends_in_its_call()) result = 14;
            if (*page_view != REPLIED) result = 19;
            const U orphan = outlives_its_maker();
            if (orphan) result = 240 + orphan;
            if (asks(NAMED) != 1) result = 15;
            // First with the token of an ordinary user, if one was there
            if (asks(TOKEN) == 2) result = 16;
            if (asks(LENDS | GetCurrentProcessId()) != 1) result = 18;
            // No other call of root meanwhile, it could help.
            const U started = asks(LATER);
            Sleep(started == 1 && sizeof(H) == 8 ? 9000 : 4000);
            const U was = asks(WAS_LATER);
            if (started != 1 || was != 1) result = 250 + was;
            for (U i = 0; i < 8; ++i)
                if (asks(KEEPS) != 1 || asks(PLAIN) != 1) result = 12;
            U code = 259;
            for (U wait = 0; low_program && wait < 200 && !OpenMutexW(SYNCHRONIZE, 0, ROOT_ASKED); ++wait) Sleep(10);
            if (low_program && !OpenMutexW(SYNCHRONIZE, 0, ROOT_ASKED)) result = 11;
            if (low_program && (!GetExitCodeProcess(low_program, &code) || code != 259)) result = 10;
            if (low_program) TerminateProcess(low_program, 0);
            looks = 0;
            SetEvent(OpenEventW(2, 0, L"Global\\WXE.Setup.Finished"));
        }
        if (status[1] == 1) return result;
        Sleep(10);
    }
    return 91;
}
static void *administrators(void) {
    static const uint8_t nt[6] = {0, 0, 0, 0, 0, 5};
    void *group;
    return AllocateAndInitializeSid(nt, 2, 32, 544, 0, 0, 0, 0, 0, 0, &group) ? group : 0;
}
static int is_administrator(void) {
    int member = 0;
    return CheckTokenMembership(0, administrators(), &member) && member;
}
static H sandbox;
#ifdef _WIN64
static int limit(H *token) {
    struct { void *sid; U attributes; } disabled = {administrators(), 0};
    H own;
    return OpenProcessToken((H)NONE, 0xf01ff, &own) && CreateRestrictedToken(own, 0, 1, &disabled, 0, 0, 0, 0, token);
}
// A program with the number of the account, but without its rights
// 0 is success, 1 to 3 a failure to start it, 10 and more its exit code.
static U starts_sandbox(void) {
    static W line[] = L"service.exe sandbox";
    H token;
    if (!limit(&token)) return 1;
    if (!(sandbox = starts(token, line))) return 2;
    U code = 259;
    for (U i = 0; i < 500 && code == 259; ++i) {
        if (sandbox_found()) return 0;
        Sleep(10);
        GetExitCodeProcess(sandbox, &code);
    }
    return code == 259 ? 3 : code;
}
#endif
// The token names the user of the desktop. It gives no right. 0 is success, 1 to 3 is
// what went wrong.
static U acts_for_somebody(void) {
    static W line[] = L"service.exe look";
    H user;
    if (!WTSQueryUserToken(WTSGetActiveConsoleSessionId(), &user)) return 1;
    ImpersonateLoggedOnUser(user);
    int open = opens(private, READS, 3);
    RevertToSelf();
    return open ? 2 : starts(user, line) ? 3 : 0;
}
static int clean_start(void) {
    W text[260];
    return !GetEnvironmentVariableW(L"SETUP_TEST_PRIVATE", text, 260) && GetCurrentDirectoryW(260, text) &&
        same(text, L"C:\\Windows\\System32");
}
static int starts_another(void) {
    H manager = OpenSCManagerW(0, 0, 1), service = OpenServiceW(manager, L"MSIServer", 0x14);
    return service && StartServiceW(service, 0, 0) && !ends(service, 0);
}

// The first step that goes wrong, DONE if there is none.
static U work(void) {
    U step = 100;
#define CHECK(x) do { ++step; if (!(x)) return step; } while (0)
    CHECK(opens(file, WRITES, 2));                                   // 101 a program
    CHECK(DeleteFileW(file));
    CHECK(opens(library, WRITES, 2));                                // 103 a shared library
    CHECK(DeleteFileW(library));
    U error = stores(0);                                             // settings of the machine
    if (error) return error;
    if ((error = stores(1))) return 10000 + error;                   // those until the next start
    step = 106;
    CHECK(refused(L"/System/etc/wxe-setup-test", WRITES, 2));        // 107 system settings
    CHECK(refused(L"/System/bin/wxe", WRITES, 3));                   // 108 a program of anyOS
    CHECK(refused(L"/System/users/passwd", WRITES, 3));              // 109 the accounts
    CHECK(refused(L"/System/users/directory/wxe.secret", READS, 3));      // 110
    CHECK(refused(L"/System/var/wxe/db/wxe-setup-test", WRITES, 2)); // 111 settings of WXE
    CHECK(starts_another());                                         // 112
    CHECK(is_administrator());                                       // 113
    CHECK(refused(private, READS, 3));                               // 114 a file of the user
    ++step;                                                          // 115, as 501 to 503
    if ((error = acts_for_somebody())) return 500 + error;
    CHECK(clean_start());                                            // 116 nothing from the starter
#ifdef _WIN64
    // Programs of 32 bits cannot make such a token in WXE yet.
    ++step;                                                          // 117, as 601 to 613
    if ((error = starts_sandbox())) return 600 + error;
#else
    ++step;
#endif
    CHECK(serves(MACHINE_PORT) && !RpcServerRegisterIf(&spec, 0, 0) && !RpcServerListen(1, 4, 1) && machine_found()); // 118
    CHECK(finds_mutex());                                            // 119 what the installer has
    CHECK(!finds_page());                                            // 120 but not its memory
    CHECK(opens(PIPE, READS, 3));                                    // 121
    CHECK(!OpenEventW(SYNCHRONIZE, 0, L"WXE.Setup.Own"));            // 122 but not its own names
    CHECK(gets_only_that(ROOT_LIMITED));                             // 123
    CHECK(kept_out(ROOT_CLOSED));                                    // 124
    CHECK(!OpenMutexW(SYNCHRONIZE, 0, ROOT_LOW) && GetLastError() == MISSING); // 125 nor what a sandbox made
    CHECK(finds_nothing_for_a_user());                               // 126
    CHECK(limited(OWN_LIMITED) && closed(OWN_CLOSED) && CreateEventW(0, 1, 1, REPLY)); // 127
    CHECK(stays_itself());                                           // 128
    CHECK(only_allowed_instances());                                 // 129
    CHECK(updates_shut_ones());                                      // 130
    CHECK(answers_on_page());                                        // 131
    return DONE;
}

static U __stdcall control(U code, U event, void *data, void *context) {
    (void)event, (void)data, (void)context;
    return code == 4 ? 0 : 1052;
}
#define FINISHED L"Global\\WXE.Setup.Finished"
static void __stdcall service_main(U count, W **args) {
    (void)count;
    H self = RegisterServiceCtrlHandlerExW(args[0], control, 0);
    U status[7] = {16, 4};
    SetServiceStatus(self, status);
    H finished = CreateEventW(0, 1, 0, FINISHED);
    status[3] = work();
    opens(status[3] == DONE ? L"C:\\Windows\\Temp\\wxe-setup-good" : L"C:\\Windows\\Temp\\wxe-setup-bad", WRITES, 2);
    SetServiceStatus(self, status);
    WaitForSingleObject(finished, 30000); // the installer still asks
    Sleep(1000);
    if (sandbox) TerminateProcess(sandbox, 0);
    status[1] = 1;
    SetServiceStatus(self, status);
}

static int called(const W *how) {
    const W *line = GetCommandLineW(), *last = line;
    for (; *line; ++line)
        if (*line == ' ' && line[1] && line[1] != ' ') last = line + 1;
    return same(last, how);
}

void mainCRTStartup(void) {
    if (called(L"sandbox")) {
        // Neither a shared library nor a setting of the machine
        if (!refused(library, WRITES, 2)) ExitProcess(10);
        if (!stores(0)) ExitProcess(11);
        if (!serves(SANDBOX_PORT)) ExitProcess(12);
        if (!finds_nothing() || !CreateMutexW(0, 0, LOW) || GetLastError() == 183) ExitProcess(14);
        if (RpcServerListen(1, 4, 1)) ExitProcess(13);
        Sleep(60000);
        ExitProcess(0);
    }
    if (called(L"com")) com_server();
    if (called(L"task")) ExitProcess(!opens(L"C:\\Windows\\Temp\\wxe-setup-task", WRITES, 2));
    const W *end = GetCommandLineW();
    while (*end) ++end;
    if (end[-9] == ' ' && end[-10] == 'd' && end[-11] == 'e' && end[-12] == 'x') {
        U pid = 0;
        for (const W *digit = end - 8; digit < end; ++digit) pid = pid << 4 | (*digit < 'a' ? *digit - '0' : *digit - 'a' + 10);
        ExitProcess(opens(private, READS, 3) ? 7 : asks(BOXED | pid));
    }
    if (called(L"parks")) ExitProcess(asks(PARK));
    if (called(L"orphan")) makes_orphan();
    if (called(L"stranger")) is_stranger();
    if (called(L"holds")) ExitProcess(asks(HOLDS | GetCurrentProcessId()));
    int stays = called(L"stays");
    // A sandbox of root never finds what the service made.
    if (called(L"low")) {
        int asked = 0;
        if (!CreateMutexW(0, 0, ROOT_LOW)) ExitProcess(14);
        // Nor does it get more through the service.
        for (U i = 0; i < 6000; ++i, Sleep(10))
            if (OpenEventW(SYNCHRONIZE, 0, REPLY) || OpenEventW(SYNCHRONIZE, 0, OWN_LIMITED)) ExitProcess(15);
            else if (!asked && machine_found()) {
                if (asks(0) != ALL) ExitProcess(16);
                asked = CreateMutexW(0, 0, ROOT_ASKED) != 0;
            }
        ExitProcess(0);
    }
    if (called(L"look")) {
        // Nobody else gets this one, also not under the same name.
        if (!CreateMutexW(0, 0, L"Global\\WXE.Setup.Look")) ExitProcess(9);
        for (U i = 0; i < 12000 && !machine_found(); ++i) Sleep(10);
        ExitProcess(!machine_found() ? 8 : sandbox_found() ? 7 : !finds_nothing() ? 9 : asks(CALLER | GetCurrentProcessId()) != 1 ? 13 : !shut_for_others() ? 17 :
                    user_tests());
    }
    const struct { const W *name; void(__stdcall *run)(U, W **); } table[] = {{name, service_main}, {0, 0}};
    if (StartServiceCtrlDispatcherW(table)) ExitProcess(0);
    // Root can do what the service must not, so a refusal there means something. The file stays.
    if (!opens(L"/System/etc/wxe-setup-root", WRITES, 2) || !opens(private, READS, 3) ||
        !opens(L"/System/users/directory/wxe.secret", READS, 3) || !opens(L"/System/bin/wxe", READS, 3)) ExitProcess(6);
    W self[260];
    GetModuleFileNameW(0, self, 260);
    CreateDirectoryW(folder, 0);
    if (!CopyFileW(self, image, 0)) ExitProcess(1);
    H manager = OpenSCManagerW(0, 0, 3);
    if (!manager) ExitProcess(2);
    H service = OpenServiceW(manager, name, 0xf01ff);
    if (!service)
        service = CreateServiceW(manager, name, name, 0xf01ff, 16, stays ? 2 : 3, 1, L"\"C:\\Program Files\\Common Files\\WXE Setup Test\\service.exe\"",
                                 0, 0, 0, 0, 0);
    if (!service) ExitProcess(3);
    SetEnvironmentVariableW(L"SETUP_TEST_PRIVATE", L"x");
    if (!installer_names() || OpenMutexW(SYNCHRONIZE, 0, L"Global\\WXE.Setup.Look")) ExitProcess(9);
#ifdef _WIN64
    static W low[] = L"service.exe low";
    H limited_root;
    if (!limit(&limited_root) || !(low_program = starts(limited_root, low))) ExitProcess(9);
    for (U i = 0; i < 500 && !OpenMutexW(SYNCHRONIZE, 0, ROOT_LOW); ++i) Sleep(10);
    if (!OpenMutexW(SYNCHRONIZE, 0, ROOT_LOW)) ExitProcess(9);
#endif
    U result = StartServiceW(service, 0, 0) ? ends(service, 1) : 4;
    if (stays) ExitProcess(result == DONE ? 0 : result ? result : 5);
    DeleteService(service);
    removes_shut_ones();
    DeleteFileW(image);
    RemoveDirectoryW(folder);
    ExitProcess(result == DONE ? 0 : result ? result : 5); // 5: no result arrived
}
