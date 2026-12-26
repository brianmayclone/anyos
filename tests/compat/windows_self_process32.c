// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
typedef uint16_t W;
API int LookupAccountSidW(const W *, const void *, W *, U *, W *, U *, U *);
API int GetUserNameW(W *, U *);
API uint8_t GetComputerObjectNameW(int, W *, U *);
API int GetComputerNameW(W *, U *);
API int GetTokenInformation(U, U, void *, U, U *);
typedef struct {
    U size, usage, pid, heap, module, threads, parent, priority, flags;
    W name[260];
} ProcessEntry;
_Static_assert(sizeof(ProcessEntry) == 556, "PROCESSENTRY32W");
API U CreateToolhelp32Snapshot(U, U);
API int Module32FirstW(U, void *);
API U D3DKMTOpenAdapterFromHdc(void *);
API U D3DKMTEscape(const void *);
API int Module32NextW(U, void *);
API int Heap32ListFirst(U, void *);
API int Heap32ListNext(U, void *);
API int Process32FirstW(U, ProcessEntry *);
API int Process32NextW(U, ProcessEntry *);
API U GetCurrentProcessId(void);
API U OpenProcess(U, int, U);
API U GetProcessId(U);
API int GetProcessTimes(U, uint64_t *, uint64_t *, uint64_t *, uint64_t *);
API int GetExitCodeProcess(U, U *);
API int OpenProcessToken(U, U, U *);
API int DuplicateHandle(U, U, U, U *, U, int, U);
API int CloseHandle(U);
API U GetLastError(void);
API U WaitForSingleObject(U, U);
API __declspec(noreturn) void ExitProcess(U);

static int equal(const W *a, const W *b) {
    while (*a && *a == *b)
        ++a, ++b;
    return *a == *b;
}
static void check_account(U token) {
    U data[6], size, n = 0, m = 0, use = 0, a = 257, b = 257;
    W user[257], host[257], name[257], domain[257];
    if (!GetTokenInformation(token, 1, data, sizeof data, &size) ||
        !GetUserNameW(user, &a) || !GetComputerNameW(host, &b))
        ExitProcess(6);
    const void *sid = (const void *)data[0];
    if (LookupAccountSidW(0, sid, 0, &n, 0, &m, &use) || GetLastError() != 122 ||
        n != a || m != b + 1 || !LookupAccountSidW(0, sid, name, &n, domain, &m, &use) ||
        n + 1 != a || m != b || use != 1 || !equal(user, name) || !equal(host, domain))
        ExitProcess(7);
    U alias[] = {0x201, 5u << 24, 32, 544};
    n = m = 257;
    if (!LookupAccountSidW(0, alias, name, &n, domain, &m, &use) || use != 4 ||
        !equal(name, L"Administrators") || !equal(domain, L"BUILTIN"))
        ExitProcess(8);
    alias[3] = 123456;
    if (LookupAccountSidW(0, alias, name, &n, domain, &m, &use) || GetLastError() != 1332 ||
        LookupAccountSidW(L"remote", sid, name, &n, domain, &m, &use) || GetLastError() != 50)
        ExitProcess(9);
}
// The driver entry points exist and refuse, so helpers of card makers take their default.
static void display_driver(void) {
    U open[5] = {1}, escape[7] = {0};
    if ((int)D3DKMTOpenAdapterFromHdc(open) >= 0 || open[1] || (int)D3DKMTEscape(escape) >= 0 ||
        D3DKMTEscape(0) != 0xc000000du)
        ExitProcess(21);
}
static void snapshot(U pid) {
    static U module[266]; // MODULEENTRY32W
    U all = CreateToolhelp32Snapshot(15, pid), list[4] = {16};
    module[0] = sizeof module;
    if (all == UINT32_MAX || !Module32FirstW(all, module) || module[2] != pid || module[5] != module[7] || !module[6] ||
        !Module32NextW(all, module) || !Heap32ListFirst(all, list) || list[1] != pid || !list[2] ||
        Heap32ListNext(all, list) || GetLastError() != 18 || !CloseHandle(all))
        ExitProcess(10);
    U h = CreateToolhelp32Snapshot(2, 0);
    ProcessEntry item;
    item.size = sizeof item - 1;
    if (h == UINT32_MAX || Process32FirstW(h, &item) || GetLastError() != 24)
        ExitProcess(11);
    item.size = sizeof item;
    if (!Process32FirstW(h, &item))
        ExitProcess(12);
    U first = item.pid, found = 0;
    do {
        if (!item.pid || !item.name[0] || !item.threads)
            ExitProcess(13);
        if (item.pid == pid)
            ++found;
    } while (Process32NextW(h, &item));
    if (GetLastError() != 18 || found != 1 || !Process32FirstW(h, &item) || item.pid != first ||
        !CloseHandle(h) || Process32NextW(h, &item) || GetLastError() != 6)
        ExitProcess(14);
}
void mainCRTStartup(void) {
    U pid = GetCurrentProcessId(), code, token, copy;
    if (!pid || OpenProcess(0x400, 0, 0) || GetLastError() != 87 ||
        OpenProcess(0x400, 0, 0x7ffffffc) || GetLastError() != 87)
        ExitProcess(1);
    code = OpenProcess(0x410, 0, pid);
    if (!code || !CloseHandle(code)) ExitProcess(20);
    U h = OpenProcess(0x400, 0, pid);
    if (!h || GetProcessId(h) != pid || !GetExitCodeProcess(h, &code) || code != 259 ||
        !OpenProcessToken(h, 8, &token))
        ExitProcess(2);
    uint64_t start, other, end, kernel, user;
    if (!GetProcessTimes(h, &start, &end, &kernel, &user) || !start || end)
        ExitProcess(16);
    check_account(token);
    if (!CloseHandle(token) || WaitForSingleObject(h, 0) != UINT32_MAX || GetLastError() != 5 ||
        DuplicateHandle(UINT32_MAX, h, UINT32_MAX, &copy, 0x100000, 0, 0))
        ExitProcess(3);
    if (!DuplicateHandle(UINT32_MAX, h, UINT32_MAX, &copy, 0x1000, 0, 0) ||
        !CloseHandle(h) || GetProcessId(h) || GetLastError() != 6 ||
        GetProcessTimes(h, &other, &end, &kernel, &user) || GetLastError() != 6 ||
        !GetProcessTimes(copy, &other, &end, &kernel, &user) || other != start ||
        GetProcessId(copy) != pid || !CloseHandle(copy))
        ExitProcess(4);
    h = OpenProcess(0x100000, 0, pid);
    if (!h || WaitForSingleObject(h, 0) != 258 || GetProcessId(h) || GetLastError() != 5 ||
        GetProcessTimes(h, &other, &end, &kernel, &user) || GetLastError() != 5 ||
        OpenProcessToken(h, 8, &token) || GetLastError() != 5 || !CloseHandle(h))
        ExitProcess(5);
    W host[257];
    host[0] = 0xfefe;
    U n = 257;
    if (GetComputerObjectNameW(0, host, &n) || GetLastError() != 87 ||
        GetComputerObjectNameW(2, host, 0) || GetLastError() != 87 ||
        GetComputerObjectNameW(2, host, &n) || GetLastError() != 1351 ||
        GetComputerObjectNameW(1, 0, &n) || GetLastError() != 1351 ||
        host[0] != 0xfefe || n != 257 || !GetComputerNameW(host, &n) || !n)
        ExitProcess(15);
    snapshot(pid);
    display_driver();
    ExitProcess(0);
}
