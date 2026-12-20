// SPDX-License-Identifier: MIT
// Read-only Win64 power API set and per-processor buffer contract.
typedef unsigned U;
#define API __declspec(dllimport) __stdcall
API void *LoadLibraryA(const char *);
API void *GetProcAddress(void *, const char *);
API void GetSystemInfo(void *);
API __declspec(noreturn) void ExitProcess(U);

void mainCRTStartup(void) {
    void *module = LoadLibraryA("api-ms-win-power-base-l1-1-0.dll");
    if (!module) ExitProcess(10);
    U (*PowerDeterminePlatformRoleEx)(U) = GetProcAddress(module, "PowerDeterminePlatformRoleEx");
    U (*CallNtPowerInformation)(U, void *, U, void *, U) = GetProcAddress(module, "CallNtPowerInformation");
    if (!PowerDeterminePlatformRoleEx || !CallNtPowerInformation) ExitProcess(11);
    U info[12], rows[64 * 6 + 1];
    GetSystemInfo(info);
    U count = info[8];
    if (!count || count > 64) ExitProcess(1);
    U role = PowerDeterminePlatformRoleEx(2);
    if (!role || role > 8 || PowerDeterminePlatformRoleEx(0)) ExitProcess(2);
    U bytes = count * 24;
    rows[0] = rows[count * 6] = 0xabcdef;
    if (CallNtPowerInformation(11, 0, 0, rows, bytes - 1) != 0xc0000023 || rows[0] != 0xabcdef)
        ExitProcess(3);
    if (CallNtPowerInformation(11, info, 4, rows, bytes) != 0xc000000d) ExitProcess(4);
    if (CallNtPowerInformation(11, 0, 0, 0, bytes) != 0xc0000005) ExitProcess(5);
    if (CallNtPowerInformation(~0u, 0, 0, rows, bytes) != 0xc00000bb) ExitProcess(6);
    if (CallNtPowerInformation(11, 0, 0, rows, bytes) || rows[count * 6] != 0xabcdef)
        ExitProcess(7);
    for (U i = 0; i < count; ++i)
        if (rows[i * 6] != i || rows[i * 6 + 3] > rows[i * 6 + 1] ||
            rows[i * 6 + 5] > rows[i * 6 + 4]) ExitProcess(8);
    rows[4] = 0xabcdef;
    if (CallNtPowerInformation(12, 0, 0, rows, 15) != 0xc0000023 ||
        CallNtPowerInformation(12, 0, 0, rows, 16) || rows[0] || rows[1] > 100 ||
        rows[2] || rows[3] != 2 || rows[4] != 0xabcdef) ExitProcess(9);
    ExitProcess(0);
}
