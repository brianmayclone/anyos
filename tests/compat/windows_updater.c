// SPDX-License-Identifier: MIT
// What installers and update services use beside COM: file information by
// handle, environment blocks, a process with a token. Exit 0, or the line.
typedef unsigned int u32;
typedef unsigned short u16;
typedef __UINTPTR_TYPE__ H;
#define STD __stdcall
#define API(type) __declspec(dllimport) type STD
API(void) ExitProcess(u32);
API(u32) GetLastError(void);
API(u32) GetTempPathW(u32, u16 *);
API(u32) GetTempFileNameW(const u16 *, const u16 *, u32, u16 *);
API(H) CreateFileW(const u16 *, u32, u32, void *, u32, u32, H);
API(int) WriteFile(H, const void *, u32, u32 *, void *);
API(int) CloseHandle(H);
API(u32) GetFileAttributesW(const u16 *);
API(int) SetFileAttributesW(const u16 *, u32);
API(int) GetFileInformationByHandleEx(H, int, void *, u32);
API(int) SetFileInformationByHandle(H, int, void *, u32);
API(u16 *) GetCommandLineW(void);
API(u32) GetModuleFileNameW(H, u16 *, u32);
API(u32) GetEnvironmentVariableW(const u16 *, u16 *, u32);
API(int) SetEnvironmentVariableW(const u16 *, const u16 *);
API(u32) WaitForSingleObject(H, u32);
API(int) GetExitCodeProcess(H, u32 *);
API(int) OpenProcessToken(H, u32, H *);
API(int) CreateProcessAsUserW(H, const u16 *, u16 *, void *, void *, int, u32, void *, const u16 *, void *, void *);
API(int) CreateEnvironmentBlock(void **, H, int);
API(int) DestroyEnvironmentBlock(void *);
API(H) EnterCriticalPolicySection(int);
API(int) LeaveCriticalPolicySection(H);
API(int) PathIsPrefixW(const u16 *, const u16 *);
API(int) PathAddExtensionW(u16 *, const u16 *);
API(u32) CharUpperBuffW(u16 *, u32);
API(int) WinHttpCheckPlatform(void);
API(int) WinHttpCrackUrl(const u16 *, u32, u32, void *);
API(int) WinHttpCreateUrl(const void *, u32, u16 *, u32 *);
API(int) WinHttpGetDefaultProxyConfiguration(void *);
API(int) WinHttpDetectAutoProxyConfigUrl(u32, u16 **);
API(int) WinHttpTimeFromSystemTime(const u16 *, u16 *);
API(int) WinHttpTimeToSystemTime(const u16 *, u16 *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static u16 dir[300], path[300], line[700], program[300];

static const u16 *variable(const u16 *block, const u16 *name) {
    while (*block) {
        u32 i = 0;
        while (name[i] && block[i] == name[i]) ++i;
        if (!name[i] && block[i] == '=') return block + i + 1;
        while (*block++) {}
    }
    return 0;
}
void STD start(void) {
    if (GetEnvironmentVariableW(L"WXE_CHILD", line, 700) == 3) ExitProcess(77); // the second process
    CHECK(GetTempPathW(300, dir) && GetTempFileNameW(dir, L"upd", 0, path));
    H file = CreateFileW(path, 0xc0010000, 7, 0, 3, 0x80, 0);
    u32 n = 0;
    CHECK(file != (H)-1 && WriteFile(file, "12345678", 8, &n, 0) && n == 8);
    struct { long long allocated, size; u32 links; unsigned char pending, directory; } info = {0};
    CHECK(GetFileInformationByHandleEx(file, 1, &info, sizeof info) && info.size == 8 && !info.pending && !info.directory);
    CHECK(!GetFileInformationByHandleEx(file, 1, &info, 4) && GetLastError() == 24);
    CHECK(SetFileAttributesW(path, 0x2002) && (GetFileAttributesW(path) & 0x2f) == 2); // NOT_CONTENT_INDEXED, HIDDEN
    CHECK(!SetFileAttributesW(path, 0x10000000) && SetFileAttributesW(path, 0x80));
    long long end = 3;
    CHECK(SetFileInformationByHandle(file, 6, &end, sizeof end) && GetFileInformationByHandleEx(file, 1, &info, sizeof info));
    CHECK(info.size == 3);
    unsigned char gone = 1;
    CHECK(SetFileInformationByHandle(file, 4, &gone, 1) && CloseHandle(file) && GetFileAttributesW(path) == ~0u);

    CHECK(PathIsPrefixW(L"C:\\Program", L"c:\\program\\x") && !PathIsPrefixW(L"C:\\Program", L"C:\\Programs"));
    static u16 name[260] = L"C:\\a.b\\file";
    CHECK(PathAddExtensionW(name, 0) && name[11] == '.' && name[14] == 'e' && !PathAddExtensionW(name, L".txt"));
    CHECK(CharUpperBuffW(name + 7, 3) == 3 && name[7] == 'F' && name[9] == 'L' && name[10] == 'e');

    static const u16 url[] = L"https://me:pw@example.org:8443/a b?c=1", clean[] = L"https://me:pw@example.org:8443/a%20b?c=1";
    struct { u32 size; u16 *scheme; u32 n, kind; u16 *host; u32 hosts; u16 port; u16 *more[1]; u32 users; u16 *password; u32 words;
             u16 *path; u32 paths; u16 *extra; u32 extras; } parts = {.size = sizeof parts, .n = 1, .hosts = 1, .users = 1,
             .words = 1, .paths = 1, .extras = 1};
    CHECK(WinHttpCheckPlatform() && WinHttpCrackUrl(url, 0, 0, &parts) && parts.port == 8443 && parts.hosts == 11);
    n = 5;
    CHECK(!WinHttpCreateUrl(&parts, 0, line, &n) && GetLastError() == 122 && n == sizeof url / 2);
    CHECK(WinHttpCreateUrl(&parts, 0, line, &n) && n == sizeof url / 2 - 1);
    for (u32 i = 0; i <= n; ++i) CHECK(line[i] == url[i]);
    n = 700;
    CHECK(WinHttpCreateUrl(&parts, 0x80000000u, line, &n) && n == sizeof clean / 2 - 1);
    for (u32 i = 0; i <= n; ++i) CHECK(line[i] == clean[i]);
    struct { u32 access; u16 *proxy, *bypass; } proxy = {9, line, line};
    u16 *script = line;
    CHECK(WinHttpGetDefaultProxyConfiguration(&proxy) && proxy.access == 1 && !proxy.proxy && !proxy.bypass);
    CHECK(!WinHttpDetectAutoProxyConfigUrl(3, &script) && GetLastError() == 12180 && !script);
    u16 day[8] = {2026, 12, 0, 24, 8, 9, 10, 0}, back[8];
    static const u16 date[] = L"Thu, 24 Dec 2026 08:09:10 GMT";
    CHECK(WinHttpTimeFromSystemTime(day, line) && WinHttpTimeToSystemTime(line, back) && back[2] == 4);
    for (u32 i = 0; i < 30; ++i) CHECK(line[i] == date[i]);
    for (u32 i = 0; i < 8; ++i) CHECK(i == 2 || back[i] == day[i]);

    H section = EnterCriticalPolicySection(1);
    CHECK(section && LeaveCriticalPolicySection(section));
    H token = 0;
    void *block = 0;
    CHECK(OpenProcessToken((H)-1, 0xf01ff, &token) && SetEnvironmentVariableW(L"WXE_CHILD", L"yes"));
    CHECK(CreateEnvironmentBlock(&block, token, 0) && variable(block, L"SystemRoot") && !variable(block, L"WXE_CHILD"));
    CHECK(DestroyEnvironmentBlock(block) && CreateEnvironmentBlock(&block, token, 1) && variable(block, L"WXE_CHILD"));
    struct { u32 size; void *more[3]; u32 numbers[8]; u16 show, bytes; void *rest[4]; } startup = {.size = sizeof startup};
    struct { H process, thread; u32 pid, tid; } child = {0};
    CHECK(GetModuleFileNameW(0, program, 300));
    CHECK(CreateProcessAsUserW(token, program, 0, 0, 0, 0, 0x400, block, 0, &startup, &child));
    CHECK(!WaitForSingleObject(child.process, 20000) && GetExitCodeProcess(child.process, &n) && n == 77);
    CHECK(DestroyEnvironmentBlock(block) && CloseHandle(token));
    CHECK(!CreateProcessAsUserW(token, program, 0, 0, 0, 0, 0, 0, 0, &startup, &child) && GetLastError() == 6);
    ExitProcess(0);
}
