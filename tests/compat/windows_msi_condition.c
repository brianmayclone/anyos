// SPDX-License-Identifier: MIT
// Native parser regression and PE32 ordinal probe. In WXE, supply a
// read-only MSI at C:\Session.msi and check the process exit code.
#include <stdint.h>
#include <stddef.h>
typedef uint16_t Unit;

#ifdef _WIN32
#define MSI __declspec(dllimport) unsigned __stdcall
MSI MsiOpenPackageA(const char *, unsigned *);
MSI MsiSetPropertyA(unsigned, const char *, const char *);
MSI MsiEvaluateConditionA(unsigned, const char *);
MSI MsiEvaluateConditionW(unsigned, const Unit *);
MSI MsiCloseHandle(unsigned);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#else
// The native harness only substitutes session and ANSI/environment I/O.
// Every condition is parsed by the same code used by the PE DLL.
#include <stdlib.h>
#include <string.h>
#define IMPORT
#define API
#define SESSION 4
#define allocate(n) calloc(1, n)
#define discard free
struct Session { unsigned script_mode, revision; };
struct Slot { struct Session *session; };
static struct Session fixture;
static struct Slot slot = { &fixture };
static const char *test_value = "";
static struct Slot *lookup(unsigned h, unsigned kind) {
    return h == 42 && kind == SESSION ? &slot : NULL;
}
static void lock_slots(void) {}
static unsigned finish(unsigned result) { return result; }
static int MultiByteToWideChar(unsigned cp, unsigned flags, const char *src, int n,
                               Unit *out, int cap) {
    if (cp || flags || (out && cap < n)) return 0;
    for (int i = 0; out && i < n; ++i) out[i] = (unsigned char)src[i];
    return n;
}
static int equals(const Unit *x, const char *y) {
    while (*x && *x == (unsigned char)*y) { ++x; ++y; }
    return !*x && !*y;
}
static unsigned MsiGetPropertyW(unsigned h, const Unit *key, Unit *out, unsigned *n) {
    if (h != 42) return 6;
    if (equals(key, "MUTATE")) ++fixture.revision;
    const char *value = equals(key, "VersionNT") ? "603" :
                        equals(key, "WXE_COND") ? test_value : "";
    unsigned len = (unsigned)strlen(value);
    if (out && !MultiByteToWideChar(0, 0, value, len + 1, out, *n)) return 234;
    *n = len;
    return 0;
}
static unsigned MsiSetPropertyA(unsigned h, const char *key, const char *value) {
    if (h != 42 || strcmp(key, "WXE_COND")) return 87;
    test_value = value;
    ++fixture.revision;
    return 0;
}
unsigned GetEnvironmentVariableW(const Unit *key, Unit *out, unsigned cap) {
    if (!equals(key, "WXE_TEST_ENV")) return 0;
    if (!out || cap < 4) return 4;
    MultiByteToWideChar(0, 0, "yes", 4, out, cap);
    return 3;
}
#include "../../libs/libwxecore/msi_condition.h"
#endif

static unsigned run(unsigned session) {
#define CHECK(expr, status) do { \
    if (MsiEvaluateConditionA(session, expr) != status || \
        MsiEvaluateConditionW(session, L##expr) != status) return __LINE__; \
} while (0)
    CHECK("", 2);
    CHECK("   ", 2);
    CHECK("VersionNT", 1);
    CHECK("VersionNT = 400", 0);
    CHECK("VersionNT >= 500", 1);
    CHECK("Not Installed", 1);
    CHECK("Not Installed And Not PATCH", 1);
    CHECK("CCP_TEST", 0);
    CHECK("Not CCP_SUCCESS And CCP_TEST", 0);
    CHECK("NOT ISSETUPDRIVEN", 1);
    CHECK("0 OR 1 AND NOT 0", 1);
    CHECK("NOT (VersionNT < 500 OR Installed)", 1);
    CHECK("1 XOR 1", 0);
    CHECK("1 EQV 1", 1);
    CHECK("1 IMP 0", 0);
    CHECK("1 OR 0 AND 0", 1);
    CHECK("WXE_COND = \"\"", 1);
    if (MsiSetPropertyA(session, "WXE_COND", "ToolBar")) return __LINE__;
    CHECK("WXE_COND", 1);
    CHECK("WXE_COND ~= \"toolbar\"", 1);
    CHECK("WXE_COND = \"toolbar\"", 0);
    CHECK("WXE_COND ~>< \"OLB\"", 1);
    CHECK("WXE_COND << \"Tool\"", 1);
    CHECK("WXE_COND >> \"Bar\"", 1);
    CHECK("WXE_COND <> 1", 1);
    CHECK("WXE_COND >= 1", 0);
    if (MsiSetPropertyA(session, "WXE_COND", "0")) return __LINE__;
    CHECK("WXE_COND", 1);
    CHECK("WXE_COND = 0", 1);
    CHECK("65538 << 1", 1);
    CHECK("65538 >> 2", 1);
    CHECK("4 >< 3", 0);
    CHECK("7 >< 2", 1);
    CHECK("-2147483648 < 0", 1);
    CHECK("2147483648", 3);
    CHECK("VersionNT =", 3);
    CHECK("1 OR (", 3);
    CHECK("0 AND 1 =", 3);
    CHECK("1 2", 3);
    CHECK("NOT", 3);
    CHECK("0 AND", 3);
    CHECK("0 AND OR", 3);
    CHECK("1 OR AND", 3);
    CHECK("1 OR XOR", 3);
    CHECK("1 OR EQV", 3);
    CHECK("1 OR IMP", 3);
    CHECK("WXE_COND = NOT", 3);
    CHECK("\"unterminated", 3);
    CHECK("1 + 2", 3);
    CHECK("(((((((((((((((((((((((((((((((((1)))))))))))))))))))))))))))))))))", 3);
#ifndef _WIN32
    CHECK("MUTATE", 3);
    CHECK("%WXE_TEST_ENV = \"yes\"", 1);
#endif
    return 0;
}
#ifdef _WIN32
void mainCRTStartup(void) {
    unsigned session = 0;
    if (MsiOpenPackageA("C:\\Session.msi", &session) || !session) ExitProcess(1);
    unsigned result = run(session);
    if (MsiCloseHandle(session) || MsiEvaluateConditionA(session, "1") != 3) ExitProcess(2);
    ExitProcess(result);
}
#else
int main(void) {
    if (MsiEvaluateConditionA(1, "1") != 3) return 1;
    return (int)run(42);
}
#endif
