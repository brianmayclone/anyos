// SPDX-License-Identifier: MIT
// Functions that the service of an updater asks for: the services that need
// another one, traces, names of volumes, fonts, blocks for an error report.
// Run it as administrator. Exit 0, or the line.
typedef unsigned int u32;
typedef unsigned short u16;
typedef unsigned long long u64;
typedef void *H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(u32);
API(u32) GetLastError(void);
API(H) OpenSCManagerW(const u16 *, const u16 *, u32);
API(H) CreateServiceW(H, const u16 *, const u16 *, u32, u32, u32, u32, const u16 *, const u16 *, u32 *, const u16 *,
                      const u16 *, const u16 *);
API(H) OpenServiceW(H, const u16 *, u32);
API(int) DeleteService(H);
API(int) CloseServiceHandle(H);
API(int) EnumDependentServicesW(H, u32, void *, u32, u32 *, u32 *);
API(u32) StartTraceW(u64 *, const u16 *, void *);
API(u32) ControlTraceW(u64, const u16 *, void *, u32);
API(u32) EnableTraceEx(const void *, const void *, u64, u32, unsigned char, u64, u64, u32, const void *);
API(u64) OpenTraceW(void *);
API(u32) ProcessTrace(const u64 *, u32, const void *, const void *);
API(u32) CloseTrace(u64);
API(int) GetVolumeNameForVolumeMountPointW(const u16 *, u16 *, u32);
API(int) GetVolumePathNamesForVolumeNameW(const u16 *, u16 *, u32, u32 *);
API(u32) WerRegisterMemoryBlock(const void *, u32);
API(u32) WerUnregisterMemoryBlock(const void *);
API(int) IsSystemResumeAutomatic(void);
API(int) AddFontResourceW(const u16 *);
API(int) RemoveFontResourceW(const u16 *);

API(H) GetModuleHandleW(const u16 *);
API(H) LocalFree(H);
API(int) ConvertStringSecurityDescriptorToSecurityDescriptorA(const char *, u32, void **, u32 *);
API(int) ConvertStringSecurityDescriptorToSecurityDescriptorW(const u16 *, u32, void **, u32 *);

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
typedef struct { u16 *name, *display; u32 status[7]; } Service;
static int same(const u16 *a, const u16 *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
void __stdcall start(void) {
    // advapi32.dll needs this library, so it is there without being asked for.
    CHECK(GetModuleHandleW(L"rpcrt4.dll"));
    {
        void *a, *w;
        u32 na = 0, nw = 0;
        CHECK(ConvertStringSecurityDescriptorToSecurityDescriptorA("D:(A;;GA;;;BA)(A;;GR;;;WD)", 1, &a, &na));
        CHECK(ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:(A;;GA;;;BA)(A;;GR;;;WD)", 1, &w, &nw));
        CHECK(na && na == nw);
        for (u32 i = 0; i < na; ++i) CHECK(((unsigned char *)a)[i] == ((unsigned char *)w)[i]);
        LocalFree(a);
        LocalFree(w);
        CHECK(!ConvertStringSecurityDescriptorToSecurityDescriptorA("no list", 1, &a, &na));
    }
    static const u16 image[] = L"C:\\updater.exe !";
    H scm = OpenSCManagerW(0, 0, 0xf003f);
    CHECK(scm);
    H base = CreateServiceW(scm, L"WxeCallsBase", 0, 0xf01ff, 16, 3, 1, image, 0, 0, 0, 0, 0);
    H one = CreateServiceW(scm, L"WxeCallsOne", L"First", 0xf01ff, 16, 3, 1, image, 0, 0, L"wxecallsbase\0", 0, 0);
    H two = CreateServiceW(scm, L"WxeCallsTwo", 0, 0xf01ff, 16, 3, 1, image, 0, 0, L"RPCSS\0WxeCallsBase\0", 0, 0);
    H other = CreateServiceW(scm, L"WxeCallsOther", 0, 0xf01ff, 16, 3, 1, image, 0, 0, L"WxeCallsBase2\0", 0, 0);
    CHECK(base && one && two && other);
    union { Service list[8]; char room[2048]; } out;
    u32 needed = 0, count = 9;
    CHECK(!EnumDependentServicesW(base, 3, 0, 0, &needed, &count) && GetLastError() == 234 && needed && !count);
    CHECK(EnumDependentServicesW(base, 3, &out, sizeof out, &needed, &count) && count == 2 && !needed);
    int first = same(out.list[0].name, L"WxeCallsOne") ? 0 : 1;
    CHECK(same(out.list[first].name, L"WxeCallsOne") && same(out.list[first].display, L"First"));
    CHECK(same(out.list[!first].name, L"WxeCallsTwo") && out.list[0].status[1] == 1 && out.list[1].status[1] == 1);
    CHECK(EnumDependentServicesW(base, 1, &out, sizeof out, &needed, &count) && !count); // none is running
    CHECK(EnumDependentServicesW(one, 3, &out, sizeof out, &needed, &count) && !count);
    CHECK(!EnumDependentServicesW(scm, 3, &out, sizeof out, &needed, &count) && GetLastError() == 6);
    H limited = OpenServiceW(scm, L"WxeCallsBase", 4);
    CHECK(limited && !EnumDependentServicesW(limited, 3, &out, sizeof out, &needed, &count) && GetLastError() == 5);
    CloseServiceHandle(limited);
    CHECK(DeleteService(other) && DeleteService(two) && DeleteService(one) && DeleteService(base));

    // No session starts, and a program is told so.
    static const u32 provider[4] = {1, 2, 3, 4};
    u64 session = 5;
    static u32 properties[64] = {sizeof properties};
    CHECK(StartTraceW(&session, L"WxeTrace", properties) == 50 && !session && StartTraceW(0, L"", properties) == 87);
    CHECK(ControlTraceW(0, L"WxeTrace", properties, 1) == 4201 && ControlTraceW(0, L"WxeTrace", 0, 1) == 87);
    CHECK(EnableTraceEx(provider, 0, 0, 1, 4, 0, 0, 0, 0) == 4201 && EnableTraceEx(0, 0, 0, 1, 4, 0, 0, 0, 0) == 87);
    session = OpenTraceW(properties);
    CHECK(session == ~0ull && ProcessTrace(&session, 1, 0, 0) == 6 && CloseTrace(session) == 6);

    // Drives have letters only.
    static u16 name[64] = {'x'};
    CHECK(!GetVolumeNameForVolumeMountPointW(L"C:\\", name, 64) && GetLastError() == 50 && !*name);
    CHECK(!GetVolumeNameForVolumeMountPointW(L"C:", name, 64) && GetLastError() == 123);
    CHECK(!GetVolumePathNamesForVolumeNameW(L"\\\\?\\Volume{0}\\", name, 64, &needed) && GetLastError() == 2);

    CHECK(!WerRegisterMemoryBlock(properties, sizeof properties) && !WerUnregisterMemoryBlock(properties));
    CHECK(WerRegisterMemoryBlock(0, 4) == 0x80070057u && !IsSystemResumeAutomatic());
    CHECK(!RemoveFontResourceW(L"C:\\Windows\\Fonts\\missing.ttf") && GetLastError() == 2);
    CHECK(!AddFontResourceW(L"C:\\Windows\\Fonts\\missing.ttf"));
    ExitProcess(0);
}
