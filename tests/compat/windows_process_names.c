// SPDX-License-Identifier: MIT
// Program names of another process, by the handle from its creation and by one
// that was opened by its number. Place it at C:\names.exe. Exit 0, or the line.
typedef unsigned int u32;
typedef unsigned short u16;
typedef void *H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(u32);
API(u32) GetLastError(void);
API(u16 *) GetCommandLineW(void);
API(void) Sleep(u32);
API(int) CloseHandle(H);
API(int) TerminateProcess(H, u32);
API(H) OpenProcess(u32, int, u32);
API(u32) GetCurrentProcessId(void);
API(int) CreateProcessW(const u16 *, u16 *, void *, void *, int, u32, void *, const u16 *, void *, void *);
API(u32) K32GetProcessImageFileNameW(H, u16 *, u32);
API(u32) K32GetModuleFileNameExW(H, H, u16 *, u32);
API(int) QueryFullProcessImageNameW(H, u32, u16 *, u32 *);
API(int) QueryFullProcessImageNameA(H, u32, char *, u32 *);

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int same(const u16 *a, const u16 *b) {
    for (;; ++a, ++b) {
        u32 x = *a, y = *b;
        if (x - 'A' < 26) x += 32;
        if (y - 'A' < 26) y += 32;
        if (x != y) return 0;
        if (!x) return 1;
    }
}
static void names(H process) {
    u16 out[128];
    char narrow[128];
    static const u16 device[] = L"\\Device\\HarddiskVolume1\\names.exe", dos[] = L"C:\\names.exe";
    CHECK(K32GetProcessImageFileNameW(process, out, 128) == sizeof device / 2 - 1 && same(out, device));
    CHECK(K32GetModuleFileNameExW(process, 0, out, 128) == sizeof dos / 2 - 1 && same(out, dos));
    u32 n = 128;
    CHECK(QueryFullProcessImageNameW(process, 0, out, &n) && n == sizeof dos / 2 - 1 && same(out, dos));
    n = 128;
    CHECK(QueryFullProcessImageNameW(process, 1, out, &n) && same(out, device));
    n = 128;
    CHECK(QueryFullProcessImageNameA(process, 0, narrow, &n) && n == sizeof dos / 2 - 1 && narrow[1] == ':');
    n = 4;
    CHECK(!QueryFullProcessImageNameW(process, 0, out, &n) && GetLastError() == 122);
}
void __stdcall start(void) {
    u16 *line = GetCommandLineW(), *end = line;
    while (*end) ++end;
    if (end[-1] == '!') {
        Sleep(20000);
        ExitProcess(0);
    }
    static u16 command[] = L"C:\\names.exe !";
    u32 startup[26] = {sizeof(H) == 8 ? 104 : 68};
    struct { H process, thread; u32 pid, tid; } child;
    CHECK(CreateProcessW(0, command, 0, 0, 0, 0, 0, 0, startup, &child));
    names(child.process);
    H opened = OpenProcess(0x1000, 0, child.pid);
    CHECK(opened);
    names(opened);
    CloseHandle(opened);
    names((H)-1);
    opened = OpenProcess(0x1000, 0, GetCurrentProcessId());
    names(opened);
    CHECK(!K32GetProcessImageFileNameW(0, command, 8) && GetLastError() == 6);
    CHECK(TerminateProcess(child.process, 0));
    ExitProcess(0);
}
