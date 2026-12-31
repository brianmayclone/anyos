// SPDX-License-Identifier: MIT
// The way of older setups through the lists of setupapi.dll: find the graphics
// card, choose a driver of the package for it and install it. "1" installs the
// signed package, "2" a changed one, which must fail. Exit code 0, or the failed line.
#include <stddef.h>
#include <stdint.h>
typedef unsigned U;
typedef unsigned short W;
typedef uintptr_t H;
#ifdef _M_IX86
#pragma pack(push, 1)
#endif
typedef struct { U size; uint8_t class[16]; U node; H reserved; } Info;
typedef struct { U size, flags, more; H other[5]; U unused; W path[260]; } Params;
typedef struct { U size, type; H reserved; W name[256], maker[256], provider[256]; U date[2]; uint64_t version; } Driver;
typedef struct { U size, date[2], compatible, length; H reserved; W section[256], inf[260], name[256], hardware[1]; } Detail;
#ifdef _M_IX86
#pragma pack(pop)
#endif
#define API(t) __declspec(dllimport) t __stdcall
API(H) SetupDiGetClassDevsW(const void *, const W *, H, U);
API(int) SetupDiEnumDeviceInfo(H, U, Info *);
API(int) SetupDiGetDeviceInstanceIdW(H, Info *, W *, U, U *);
API(int) SetupDiGetDeviceRegistryPropertyW(H, Info *, U, U *, void *, U, U *);
API(int) SetupDiGetDeviceInstallParamsW(H, Info *, Params *);
API(int) SetupDiSetDeviceInstallParamsW(H, Info *, const Params *);
API(int) SetupDiBuildDriverInfoList(H, Info *, U);
API(int) SetupDiEnumDriverInfoW(H, Info *, U, U, Driver *);
API(int) SetupDiGetDriverInfoDetailW(H, Info *, Driver *, void *, U, U *);
API(int) SetupDiSetSelectedDriverW(H, Info *, Driver *);
API(int) SetupDiInstallDevice(H, Info *);
API(int) SetupDiCallClassInstaller(U, H, Info *);
API(int) SetupDiDestroyDeviceInfoList(H);
API(U) CM_Get_Device_IDW(U, W *, U, U);
API(U) CM_Get_DevNode_Status(U *, U *, U, U);
API(U) GetLastError(void);
API(const W *) GetCommandLineW(void);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static int starts(const W *text, const W *with) {
    while (*with && *text == *with) ++text, ++with;
    return !*with;
}
static const uint8_t display[16] = {0x68, 0xe9, 0x36, 0x4d, 0x25, 0xe3, 0xce, 0x11, 0xbf, 0xc1, 8, 0, 0x2b, 0xe1, 3, 0x18};
static Params params;
static Driver driver;
static union { Detail detail; uint8_t bytes[8192]; } more;

void start(void) {
    const W *line = GetCommandLineW();
    W mode = 0, text[256];
    while (*line) mode = *line++;
    CHECK(sizeof(Info) == (sizeof(H) == 8 ? 32 : 28) && sizeof(Params) == (sizeof(H) == 8 ? 584 : 556));
    CHECK(sizeof(Driver) == (sizeof(H) == 8 ? 1568 : 1564) && sizeof(Detail) == (sizeof(H) == 8 ? 1584 : 1570));
    H set = SetupDiGetClassDevsW(display, 0, 0, 2);
    CHECK(set != (H)-1);
    Info info = {.size = sizeof info};
    U found = 0, size, kind, state, problem;
    for (U i = 0; !found && SetupDiEnumDeviceInfo(set, i, &info); ++i) {
        CHECK(SetupDiGetDeviceInstanceIdW(set, &info, text, 256, &size) && !text[size - 1]);
        found = starts(text, L"PCI\\VEN_1AF4&DEV_1050&SUBSYS_");
    }
    CHECK(found);
    W same[256];
    CHECK(!CM_Get_Device_IDW(info.node, same, 256, 0) && starts(same, text));
    CHECK(!CM_Get_DevNode_Status(&state, &problem, info.node, 0));
    CHECK(!SetupDiGetDeviceRegistryPropertyW(set, &info, 1, &kind, 0, 0, &size) && GetLastError() == 122 && size > 60);
    CHECK(SetupDiGetDeviceRegistryPropertyW(set, &info, 1, &kind, text, sizeof text, &size) && kind == 7);
    params.size = sizeof params;
    CHECK(SetupDiGetDeviceInstallParamsW(set, &info, &params));
    const W *folder = mode == '2' ? L"C:\\Users\\Public\\bad" : L"C:\\Users\\Public\\gfx";
    for (U i = 0; i < 21; ++i) params.path[i] = folder[i];
    CHECK(SetupDiSetDeviceInstallParamsW(set, &info, &params));
    CHECK(SetupDiBuildDriverInfoList(set, &info, 2));
    driver.size = sizeof driver;
    CHECK(SetupDiEnumDriverInfoW(set, &info, 2, 0, &driver));
    CHECK(driver.name[0] && driver.provider[0] && driver.date[1] && driver.version);
    more.detail.size = sizeof more.detail;
    CHECK(SetupDiGetDriverInfoDetailW(set, &info, &driver, &more, sizeof more, &size));
    CHECK(starts(more.detail.inf, folder) && more.detail.section[0] && more.detail.hardware[0] == 'P');
    CHECK(!SetupDiInstallDevice(set, &info) && GetLastError() == 0xe0000203u);
    CHECK(SetupDiSetSelectedDriverW(set, &info, &driver));
    if (mode == '1') CHECK(SetupDiCallClassInstaller(2, set, &info));
    if (mode == '2') CHECK(!SetupDiCallClassInstaller(2, set, &info) && GetLastError() == 0x800b0100u);
    CHECK(SetupDiDestroyDeviceInfoList(set));
    ExitProcess(0);
}
