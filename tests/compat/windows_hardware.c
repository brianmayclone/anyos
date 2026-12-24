// SPDX-License-Identifier: MIT
// HKLM\HARDWARE\DESCRIPTION\System as programs read it, PE32 and PE32+.
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport) __stdcall
#ifdef _M_IX86
typedef unsigned H;
#else
typedef unsigned long long H;
#endif
#define HKLM ((H)(int)0x80000002)
API long RegOpenKeyExW(H, const W *, U, U, H *);
API long RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API long RegQueryInfoKeyW(H, W *, U *, U *, U *, U *, U *, U *, U *, U *, U *, void *);
API long RegEnumKeyExW(H, U, W *, U *, U *, W *, U *, void *);
API long RegEnumValueW(H, U, W *, U *, U *, U *, void *, U *);
API long RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
API long RegCloseKey(H);
API U GetActiveProcessorCount(W);
API U CallNtPowerInformation(U, void *, U, void *, U);
API __declspec(noreturn) void ExitProcess(U);
static U text(H key, const W *name) {
    W value[128];
    U type = 0, bytes = sizeof value;
    if (RegQueryValueExW(key, name, 0, &type, value, &bytes) || type != 1 || bytes < 4) return 0;
    U n = 0;
    while (value[n]) ++n;
    return 2 * (n + 1) == bytes;
}
void mainCRTStartup(void) {
    H key, cpu, same;
    U keys = 0, values = 0, longest = 0, count = GetActiveProcessorCount(0xffff), type, bytes, mhz;
    if (RegOpenKeyExW(HKLM, L"HARDWARE\\DESCRIPTION\\System\\CentralProcessor", 0, 0x20019, &key)) ExitProcess(1);
    if (RegQueryInfoKeyW(key, 0, 0, 0, &keys, &longest, 0, &values, 0, 0, 0, 0) || keys != count || values || !longest) ExitProcess(2);
    for (U i = 0;; ++i) {
        W name[16];
        U units = 16;
        long error = RegEnumKeyExW(key, i, name, &units, 0, 0, 0, 0);
        if (error == 259) {
            if (i != count) ExitProcess(3);
            break;
        }
        if (error || !units || RegOpenKeyExW(key, name, 0, 0x20019, &cpu)) ExitProcess(4);
        if (!text(cpu, L"ProcessorNameString") || !text(cpu, L"VendorIdentifier") || !text(cpu, L"identifier")) ExitProcess(5);
        bytes = 4;
        if (RegQueryValueExW(cpu, L"~MHz", 0, &type, &mhz, &bytes) || type != 4 || bytes != 4 || mhz < 100) ExitProcess(6);
        units = 16;
        if (RegEnumValueW(cpu, 0, name, &units, 0, 0, 0, 0) || name[0] != '~' || units != 4) ExitProcess(7);
        bytes = 3;
        if (RegQueryValueExW(cpu, L"~MHz", 0, 0, &mhz, &bytes) != 234 || bytes != 4) ExitProcess(8);
        RegCloseKey(cpu);
    }
    if (RegOpenKeyExW(key, L"64", 0, 0x20019, &same) != 2 || RegOpenKeyExW(key, L"00", 0, 0x20019, &same) != 2) ExitProcess(9);
    RegCloseKey(key);
    // Step by step, in lower case and in the other view
    if (RegOpenKeyExW(HKLM, L"hardware", 0, 0x20119, &key) || RegOpenKeyExW(key, L"description\\system\\bios", 0, 0x20119, &same)) ExitProcess(10);
    if (!text(same, L"SystemManufacturer") || !text(same, L"BIOSVendor")) ExitProcess(11);
    RegCloseKey(same);
    if (RegCreateKeyExW(key, L"Probe", 0, 0, 0, 0x20006, 0, &same, 0) != 5) ExitProcess(12);
    if (RegOpenKeyExW(HKLM, L"HARDWAREX", 0, 0x20019, &same) != 2) ExitProcess(13);
    RegCloseKey(key);
    U rows[64 * 6];
    if (CallNtPowerInformation(11, 0, 0, rows, count * 24) || rows[1] < 100) ExitProcess(14);
    ExitProcess(0);
}
