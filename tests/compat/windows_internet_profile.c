// SPDX-License-Identifier: MIT
// Run only in a clean, disposable WXE guest. No HTTP requests or PAC execution.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(U);
API(U) GetLastError(void);
API(void *) GlobalFree(void *);
API(long) RegCreateKeyExW(H, const W *, U, void *, U, U, void *, H *, U *);
API(long) RegSetValueExW(H, const W *, U, U, const void *, U);
API(long) RegCloseKey(H);
API(long) RegDeleteKeyW(H, const W *);
API(int) WinHttpGetIEProxyConfigForCurrentUser(void *);
API(int) WinHttpGetDefaultProxyConfiguration(void *);
API(int) InternetQueryOptionW(H, U, void *, U *);

typedef struct { int detect; W *url, *proxy, *bypass; } Config;
typedef struct { U id; union { U flags; W *text; U time[2]; } value; } Option;
typedef struct { U size; W *name; U count, error; Option *options; } List;
_Static_assert(sizeof(Config) == 4 * sizeof(H), "WINHTTP_CURRENT_USER_IE_PROXY_CONFIG");
_Static_assert(sizeof(Option) == (sizeof(H) == 4 ? 12 : 16), "INTERNET_PER_CONN_OPTIONW");
_Static_assert(sizeof(List) == (sizeof(H) == 4 ? 20 : 32), "INTERNET_PER_CONN_OPTION_LISTW");

static const W path[] = L"Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings";
static const W proxy[] = L"proxy.invalid:8080", bypass[] = L"<local>;büro.invalid";
static const W url[] = L"https://config.invalid/test.pac";

static int matches(W *actual, const W *expected) {
    if (!actual || !expected) return actual == expected;
    unsigned i = 0;
    while (expected[i] && actual[i] == expected[i]) ++i;
    int equal = actual[i] == expected[i];
    return !GlobalFree(actual) && equal;
}

#define CHECK(x) do { if (!(x)) return __LINE__; } while (0)
// An unsupported connection or a later invalid entry must not hand the
// caller a partially filled list of strings that it would have to free.
static U rejected_options(void) {
    W marker[] = L"unchanged", name[] = L"other connection";
    Option items[2] = {{2, {.text = marker}}, {3, {.text = marker}}};
    List list = {sizeof(List), name, 2, UINT32_MAX, items};
    U size = sizeof list;
    CHECK(!InternetQueryOptionW(0, 75, &list, &size) && GetLastError() == 50);
    CHECK(items[0].value.text == marker && items[1].value.text == marker);
    list.name = 0;
    const U invalid[] = {2, UINT32_MAX}; // duplicate proxy server, unknown option
    for (U i = 0; i < 2; ++i) {
        size = sizeof list;
        list.error = UINT32_MAX;
        items[1].id = invalid[i];
        CHECK(!InternetQueryOptionW(0, 75, &list, &size) && GetLastError() == 87);
        CHECK(list.error == 1 && items[0].value.text == marker && items[1].value.text == marker);
    }
    return 0;
}

static U check_profile(U flags) {
    // The WXE machine default stays direct even when HKCU names a proxy.
    struct { U access; W *proxy, *bypass; } defaults = {0};
    CHECK(WinHttpGetDefaultProxyConfiguration(&defaults));
    CHECK(defaults.access == 1 && !defaults.proxy && !defaults.bypass);
    Config cfg;
    int ok = WinHttpGetIEProxyConfigForCurrentUser(&cfg);
    CHECK(flags == 1 ? !ok && GetLastError() == 2 : ok);
    CHECK(cfg.detect == !!(flags & 8));
    CHECK(matches(cfg.proxy, flags & 2 ? proxy : 0));
    CHECK(matches(cfg.bypass, flags & 2 ? bypass : 0));
    CHECK(matches(cfg.url, flags & 4 ? url : 0));

    Option options[4];
    for (U i = 0; i < 4; ++i) options[i].id = i + 1;
    List list = {sizeof(List), 0, 4, 0, options};
    U size = sizeof(List) - 1;
    CHECK(!InternetQueryOptionW(0, 75, &list, &size) && GetLastError() == 122);
    CHECK(size == sizeof(List));
    CHECK(InternetQueryOptionW(0, 75, &list, &size) && size == sizeof(List));
    CHECK(options[0].value.flags == flags);
    CHECK(matches(options[1].value.text, flags & 2 ? proxy : 0));
    CHECK(matches(options[2].value.text, flags & 2 ? bypass : 0));
    CHECK(matches(options[3].value.text, flags & 4 ? url : 0));
    return 0;
}

static U exercise(H key) {
    U enabled = 1;
    CHECK(!RegSetValueExW(key, L"ProxyEnable", 0, 4, &enabled, sizeof enabled));
    CHECK(!RegSetValueExW(key, L"AutoDetect", 0, 4, &enabled, sizeof enabled));
    CHECK(!RegSetValueExW(key, L"ProxyServer", 0, 1, proxy, sizeof proxy));
    CHECK(!RegSetValueExW(key, L"ProxyOverride", 0, 1, bypass, sizeof bypass));
    CHECK(!RegSetValueExW(key, L"AutoConfigURL", 0, 1, url, sizeof url));
    U result = rejected_options();
    if (result) return result;
    result = check_profile(2 | 4 | 8);
    if (result) return result;
    enabled = 0;
    CHECK(!RegSetValueExW(key, L"ProxyEnable", 0, 4, &enabled, sizeof enabled));
    return check_profile(4 | 8);
}

void start(void) {
    H key, current = (H)(int32_t)0x80000001;
    U disposition = 0, result = check_profile(1);
    if (result) ExitProcess(result);
    // Never edit or remove a pre-existing key.
    if (RegCreateKeyExW(current, path, 0, 0, 1, 3, 0, &key, &disposition)) ExitProcess(101);
    if (disposition != 1) {
        RegCloseKey(key);
        ExitProcess(102);
    }
    result = exercise(key);
    long closed = RegCloseKey(key);
    if (RegDeleteKeyW(current, path) || closed) ExitProcess(103);
    ExitProcess(result ? result : check_profile(1));
}
