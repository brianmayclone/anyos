// SPDX-License-Identifier: MIT
// Disposable guest. Compile windows_msi_shared.wxs with wixl -a x64 and
// two nonempty files first.txt and second.txt. Supply C:\shared.msi.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
API U MsiInstallProductW(const W *, const W *);
API int MsiQueryFeatureStateW(const W *, const W *);
API U MsiConfigureProductExW(const W *, int, int, const W *);
API long RegCreateKeyExW(H, const W *, U, void *, U, U, void *, H *, U *);
API long RegOpenKeyExW(H, const W *, U, U, H *);
API long RegSetValueExW(H, const W *, U, U, const void *, U);
API long RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API long RegCloseKey(H);
API long RegDeleteKeyW(H, const W *);
API __declspec(noreturn) void ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(256u + __LINE__); } while (0)
#define MACHINE ((H)(intptr_t)(int)0x80000002)
static const W product[] = L"{FF7ED672-E765-4711-891B-6E95D0ACF071}";
static const W path[] = L"SYSTEM\\WxeShared2673", package[] = L"C:\\shared.msi";
static const W final[] = L"second-value";
static const W original[] = L"original";

static int missing(H key) {
    U n = 0;
    return RegQueryValueExW(key, L"Marker", 0, 0, 0, &n) == 2;
}

static int matches(H key, const W *name, const W *expected, U bytes) {
    W value[32];
    U n = sizeof value, type = 0;
    if (RegQueryValueExW(key, name, 0, &type, value, &n) || type != 1 || n != bytes) return 0;
    for (U i = 0; i < bytes / sizeof(W); ++i)
        if (value[i] != expected[i]) return 0;
    return 1;
}

#ifdef SOFTWARE_CONTROL
// Probe each view independently, including when removal left an empty key.
static int software(U view, int present) {
    static const W x86[] = L"x86-partner", x64[] = L"x64";
    H key;
    long status = RegOpenKeyExW(MACHINE, L"SOFTWARE\\WxeShared2673", 0, 1 | view, &key);
    if (status) return !present && status == 2;
    int ok = !present ? missing(key) : view == 0x100
        ? matches(key, L"Marker", x64, sizeof x64)
        : matches(key, L"Marker", x86, sizeof x86);
    return !RegCloseKey(key) && ok;
}
#define VIEWS(x64, x86) CHECK(software(0x100, (x64)) && software(0x200, (x86)))
#else
#define VIEWS(x64, x86) ((void)0)
#endif

#ifdef TRACE_CLAIMS
API void OutputDebugStringA(const char *);
// WXE diagnostic only. This is the shared_value ID for SYSTEM\WxeShared2673
// and Marker. The test verdict uses the visible values, never this counter.
static void counter(U view, char *out) {
    H key;
    long status = RegOpenKeyExW(MACHINE,
        L"Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\WxeSharedValues", 0, 1 | view, &key);
    U n = sizeof(U), count = 0, type = 0;
    if (!status) {
        status = RegQueryValueExW(key, L"39F5BE1BC163D8E4", 0, &type, &count, &n);
        if (RegCloseKey(key)) status = 6;
    }
    for (U i = 0; i < 8; ++i) {
        if (status == 2) out[i] = '-';
        else if (status || type != 4 || n != sizeof(U)) out[i] = '?';
        else out[i] = "0123456789ABCDEF"[(count >> (28 - 4 * i)) & 15];
    }
}

static void trace(char stage) {
    char line[] = "CLAIM stage=X x64=XXXXXXXX x86=XXXXXXXX\n";
    line[12] = stage;
    counter(0x100, line + 18);
    counter(0x200, line + 31);
    OutputDebugStringA(line);
}
#else
#define trace(stage) ((void)0)
#endif

#ifdef TWO_PRODUCTS
// Select a single order on a fresh disk when a failure would
// prevent the next iteration or leave registration state behind.
#ifndef ORDER_MASK
#define ORDER_MASK 3
#endif
#if ORDER_MASK < 1 || ORDER_MASK > 3
#error Expected bit 0 for product first or bit 1 for partner first
#endif
API const W *GetCommandLineW(void);

static int trailing(const W *text, const W *suffix) {
    U n = 0, m = 0;
    while (text[n]) ++n;
    while (suffix[m]) ++m;
    if (m > n) return 0;
    for (U i = 0; i < m; ++i)
        if (text[n - m + i] != suffix[i]) return 0;
    return 1;
}
#endif

void mainCRTStartup(void) {
    H key;
    // Keep the key nonempty even if MSI removes its last authored value.
    static const W guard[] = L"unrelated";
#ifdef TWO_PRODUCTS
    static const W partner[] = L"{A8ED80E3-0791-437A-B026-F45F43465C6C}";
    const W *line = GetCommandLineW();
    int same = trailing(line, L" --stage-same");
    int different = trailing(line, L" --stage-different");
    int stage = same || different || trailing(line, L" --stage");
    int resume = trailing(line, L" --resume");
    CHECK(!(stage || resume) || ORDER_MASK != 3);
    if (resume) {
        CHECK(!RegOpenKeyExW(MACHINE, path, 0, 0xf003f, &key));
        CHECK(matches(key, L"Keep", guard, sizeof guard));
    } else
#endif
    {
        U disposition;
        CHECK(!RegCreateKeyExW(MACHINE, path, 0, 0, 0, 0xf003f, 0, &key, &disposition));
        CHECK(disposition == 1);
        CHECK(!RegSetValueExW(key, L"Keep", 0, 1, guard, sizeof guard));
    }
#ifdef TWO_PRODUCTS
    for (U reverse = 0; reverse < 2; ++reverse) {
        if (!(ORDER_MASK & (1u << reverse))) continue;
        const W *first = reverse ? partner : product;
        const W *last = reverse ? product : partner;
        if (!resume) {
            CHECK(missing(key));
            static const W partner_path[] = L"C:\\partner.msi";
#ifdef INSTALL_PARTNER_FIRST
            const W *start = partner_path, *next = package;
#else
            const W *start = package, *next = partner_path;
#endif
            if (same || different) {
                const W *seed = same ? final : original;
                U bytes = same ? sizeof final : sizeof original;
                CHECK(!RegSetValueExW(key, L"Marker", 0, 1, seed, bytes));
                CHECK(matches(key, L"Marker", seed, bytes));
            }
            VIEWS(0, 0);
            trace('0');
            CHECK(!MsiInstallProductW(start, 0));
            VIEWS(start == package, start == partner_path);
            trace('1');
            CHECK(matches(key, L"Marker", final, sizeof final));
            CHECK(!MsiInstallProductW(next, 0));
        }
        VIEWS(1, 1);
        trace(resume ? 'R' : '2');
        CHECK(matches(key, L"Marker", final, sizeof final));
        CHECK(MsiQueryFeatureStateW(first, L"Main") == 3);
        CHECK(MsiQueryFeatureStateW(last, L"Main") == 3);
        if (stage) {
            CHECK(!RegCloseKey(key));
            ExitProcess(0);
        }
        CHECK(!MsiConfigureProductExW(first, 0, 2, L"REMOVE=ALL"));
        CHECK(!RegCloseKey(key));
        CHECK(!RegOpenKeyExW(MACHINE, path, 0, 0xf003f, &key));
        CHECK(MsiQueryFeatureStateW(last, L"Main") == 3);
        CHECK(matches(key, L"Keep", guard, sizeof guard));
        VIEWS(reverse, !reverse);
        trace('3');
        if (missing(key)) ExitProcess(110 + reverse);
        CHECK(matches(key, L"Marker", final, sizeof final));
        CHECK(!MsiConfigureProductExW(last, 0, 2, L"REMOVE=ALL"));
        CHECK(!RegCloseKey(key));
        CHECK(!RegOpenKeyExW(MACHINE, path, 0, 0xf003f, &key));
        VIEWS(0, 0);
        trace('4');
        CHECK(matches(key, L"Keep", guard, sizeof guard));
        if (!missing(key)) {
            if (matches(key, L"Marker", original, sizeof original)) ExitProcess(101);
            if (matches(key, L"Marker", final, sizeof final)) ExitProcess(102);
            ExitProcess(103);
        }
    }
#else
    for (U seeded = 0; seeded <= 1; ++seeded) {
        CHECK(missing(key));
        if (seeded) {
            CHECK(!RegSetValueExW(key, L"Marker", 0, 1, original, sizeof original));
            CHECK(matches(key, L"Marker", original, sizeof original));
        }
        CHECK(!MsiInstallProductW(package, 0));
        CHECK(matches(key, L"Marker", final, sizeof final));
#ifndef DIRECT_REMOVE
        CHECK(!MsiInstallProductW(package, 0));
        CHECK(matches(key, L"Marker", final, sizeof final));
#endif
        CHECK(MsiQueryFeatureStateW(product, L"Main") == 3);
        CHECK(!MsiConfigureProductExW(product, 0, 2, L"REMOVE=ALL"));
        CHECK(!RegCloseKey(key));
        CHECK(!RegOpenKeyExW(MACHINE, path, 0, 0xf003f, &key));
        CHECK(matches(key, L"Keep", guard, sizeof guard));
        // RemoveRegistryValues removes the authored REG_SZ on uninstall.
        if (!missing(key)) {
            if (!seeded) ExitProcess(100);
            if (matches(key, L"Marker", original, sizeof original)) ExitProcess(101);
            if (matches(key, L"Marker", final, sizeof final)) ExitProcess(102);
            ExitProcess(103);
        }
    }
#endif
    CHECK(!RegCloseKey(key));
    CHECK(!RegDeleteKeyW(MACHINE, path));
    ExitProcess(0);
}
