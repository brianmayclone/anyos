// SPDX-License-Identifier: MIT
// The registry lists the time zones, and the current one is among them.
#include <stdint.h>
typedef unsigned U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
#ifdef _M_IX86
#define CALL __stdcall
#else
#define CALL
#endif
API U CALL GetTimeZoneInformation(void *);
API int CALL lstrcmpiW(const W *, const W *);
API long CALL RegOpenKeyExW(H, const W *, U, U, H *);
API long CALL RegEnumKeyExW(H, U, W *, U *, U *, W *, U *, void *);
API long CALL RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API long CALL RegCloseKey(H);
API long CALL RegLoadMUIStringW(H, const W *, W *, U, U *, U, const W *);
API U CALL GetDynamicTimeZoneInformation(void *);
API __declspec(noreturn) void CALL ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

typedef struct { int bias; W standard[32], winter[8]; int standard_bias; W daylight[32], summer[8]; int daylight_bias; } Zone;
typedef struct { int bias, standard_bias, daylight_bias; W winter[8], summer[8]; } Rule;
static Zone now;
static W name[256], text[128];
void start(void) {
    H list, key;
    CHECK(1, GetTimeZoneInformation(&now) != ~0u);
    // 0x100 and 0x200 select a view, both show the same list.
    static const U views[] = {0, 0x100, 0x200};
    U counts[3], current = 0, berlin = 0;
    for (U v = 0; v < 3; ++v) {
        CHECK(2, !RegOpenKeyExW((H)(intptr_t)(int)0x80000002, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones", 0, 0x20019 | views[v], &list));
        for (U i = 0;; ++i) {
            U n = 256, type, size = sizeof(Rule);
            Rule rule;
            long error = RegEnumKeyExW(list, i, name, &n, 0, 0, 0, 0);
            if (error == 259) { counts[v] = i; break; }
            CHECK(3, !error);
            CHECK(4, !RegOpenKeyExW(list, name, 0, 0x20019, &key));
            CHECK(5, !RegQueryValueExW(key, L"TZI", 0, &type, &rule, &size) && type == 3 && size == 44);
            CHECK(6, rule.bias >= -14 * 60 && rule.bias <= 12 * 60 && !rule.winter[1] == !rule.summer[1]);
            size = sizeof text;
            CHECK(7, !RegQueryValueExW(key, L"Display", 0, &type, text, &size) && type == 1 && text[0] == '(');
            size = sizeof text;
            CHECK(8, !RegQueryValueExW(key, L"Dlt", 0, &type, text, &size) && type == 1 && size <= 64);
            size = sizeof text;
            CHECK(9, !RegQueryValueExW(key, L"Std", 0, &type, text, &size) && type == 1 && size <= 64);
            if (!lstrcmpiW(text, now.standard)) { ++current; CHECK(10, rule.bias == now.bias); }
            if (!lstrcmpiW(text, L"W. Europe Standard Time")) {
                ++berlin;
                CHECK(11, rule.bias == -60 && rule.daylight_bias == -60 && rule.winter[1] == 10 && rule.winter[3] == 5 &&
                              rule.winter[4] == 3 && rule.summer[1] == 3 && rule.summer[4] == 2);
            }
            RegCloseKey(key);
        }
        RegCloseKey(list);
    }
    CHECK(12, counts[0] > 40 && counts[0] == counts[1] && counts[0] == counts[2]);
    CHECK(13, current == 3 && berlin == 3);
    // The current zone names its key in the list.
    static struct { Zone zone; W key[128]; unsigned char disabled; } dynamic;
    U type, size = sizeof text;
    CHECK(14, GetDynamicTimeZoneInformation(&dynamic) != ~0u);
    CHECK(15, !RegOpenKeyExW((H)(intptr_t)(int)0x80000002, L"SYSTEM\\CurrentControlSet\\Control\\TimeZoneInformation", 0, 0x20019, &key));
    CHECK(16, !RegQueryValueExW(key, L"TimeZoneKeyName", 0, &type, text, &size) && type == 1 && !lstrcmpiW(text, dynamic.key));
    // Without a reference to a resource the text itself is the result.
    CHECK(17, !RegLoadMUIStringW(key, L"StandardName", name, sizeof name, &size, 0, 0) && !lstrcmpiW(name, now.standard));
    CHECK(18, RegLoadMUIStringW(key, L"StandardName", name, 8, &size, 0, 0) == 234 && size > 8);
    CHECK(19, !RegLoadMUIStringW(key, L"StandardName", name, 8, 0, 1, 0) && !name[3] && name[2] == now.standard[2]);
    CHECK(20, RegLoadMUIStringW(key, L"MUI_Std", name, sizeof name, &size, 0, 0) == 2);
    RegCloseKey(key);
    ExitProcess(0);
}
