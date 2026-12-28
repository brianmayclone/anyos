// SPDX-License-Identifier: MIT
// The import libraries deliberately name two different Windows modules.
#include <stdint.h>
#define I __declspec(dllimport)
I void ExitProcess(unsigned);
I void GetSystemTime(uint16_t *);
I int SystemTimeToFileTime(const uint16_t *, uint64_t *);
I int FileTimeToSystemTime(const uint64_t *, uint16_t *);
I unsigned GetTempPathW(unsigned, uint16_t *);
I unsigned GetDriveTypeW(const uint16_t *);
I int CompareStringW(unsigned, unsigned, const uint16_t *, int, const uint16_t *, int);
I int GetVersionExW(unsigned *);
I void *CreateFileMappingW(void *, void *, unsigned, unsigned, unsigned, const void *);
I void *MapViewOfFile(void *, unsigned, unsigned, unsigned, uintptr_t);
I int UnmapViewOfFile(void *);
I int CloseHandle(void *);

I unsigned GetCurrentProcessId(void);
I unsigned GetCurrentThreadId(void);
I unsigned GetProcessId(void *);
I unsigned GetThreadId(void *);
I int GetExitCodeProcess(void *, unsigned *);
I void GetCurrentThreadStackLimits(uintptr_t *, uintptr_t *);
I int GlobalMemoryStatusEx(void *);
I int GetDateFormatW(unsigned, unsigned, const uint16_t *, const uint16_t *, uint16_t *, int);

I int GetSystemTimes(uint64_t *, uint64_t *, uint64_t *);
I int EnumTimeFormatsEx(int (*)(const uint16_t *, intptr_t), const uint16_t *, unsigned, intptr_t);
I int FindStringOrdinal(unsigned, const uint16_t *, int, const uint16_t *, int, int);
I int K32EnumProcessModules(void *, uintptr_t *, unsigned, unsigned *);
I unsigned K32GetModuleBaseNameW(void *, uintptr_t, uint16_t *, unsigned);
I int QueryFullProcessImageNameW(void *, unsigned, uint16_t *, unsigned *);
I uintptr_t GetModuleHandleW(const uint16_t *);
static int format(const uint16_t *value, intptr_t arg) {
    *(int *)arg = value && *value;
    return 1;
}

static int test(void) {
    uint16_t now[8], back[8], temp[260];
    uint64_t ticks;
    GetSystemTime(now);
    if (!SystemTimeToFileTime(now, &ticks) || !FileTimeToSystemTime(&ticks, back)) return 10;
    for (unsigned i = 0; i != 8; ++i) if (now[i] != back[i]) return 11;
    unsigned n = GetTempPathW(260, temp);
    if (!n || n >= 260 || temp[n] || GetDriveTypeW(L"C:\\") < 2) return 12;
    if (CompareStringW(0x409, 1, L"TeSt", -1, L"test", -1) != 2) return 13;
    unsigned version[69] = {276};
    if (!GetVersionExW(version) || version[1] != 10 || !version[3]) return 14;
    void *section = CreateFileMappingW((void *)-1, 0, 4, 0, 4096, 0);
    if (!section) return 15;
    volatile unsigned *p = MapViewOfFile(section, 2, 0, 0, 4096);
    if (!p) return 16;
    p[1023] = 123;
    if (p[1023] != 123 || !UnmapViewOfFile((void *)p) || !CloseHandle(section)) return 17;
    unsigned code;
    if (GetProcessId((void *)-1) != GetCurrentProcessId() ||
        GetThreadId((void *)-2) != GetCurrentThreadId() ||
        !GetExitCodeProcess((void *)-1, &code) || code != 259) return 18;
    uintptr_t low, high;
    GetCurrentThreadStackLimits(&low, &high);
    if (low >= (uintptr_t)&code || high <= (uintptr_t)&code) return 19;
    uint64_t memory[8] = {64};
    if (!GlobalMemoryStatusEx(memory) || !memory[1] || memory[2] > memory[1]) return 20;
    if (GetDateFormatW(0x409, 0, now, L"yyyy-MM-dd", temp, 260) != 11 ||
        temp[4] != '-' || temp[7] != '-') return 21;
    uint64_t idle, kernel, user;
    if (!GetSystemTimes(&idle, &kernel, &user) || kernel < idle || !(kernel | user)) return 22;
    int seen = 0;
    if (!EnumTimeFormatsEx(format, L"en-US", 0, (intptr_t)&seen) || !seen) return 23;
    if (FindStringOrdinal(0x400000, L"xyAbC", -1, L"abc", -1, 1) != 2) return 24;
    uintptr_t module;
    unsigned required;
    if (!K32EnumProcessModules((void *)-1, &module, sizeof module, &required) ||
        module != GetModuleHandleW(0) || required < 3 * sizeof module) return 25;
    if (K32GetModuleBaseNameW((void *)-1, module, temp, 260) != 12 || temp[0] != 'w') return 26;
    required = 260;
    if (!QueryFullProcessImageNameW((void *)-1, 0, temp, &required) || required <= 12) return 27;
    return 42;
}
void mainCRTStartup(void) { ExitProcess(test()); }
