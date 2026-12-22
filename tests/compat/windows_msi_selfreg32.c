// SPDX-License-Identifier: MIT
// Build this source as the installed DLL and two independent PE32 clients.
// The DLL reports its own invocation through a process-local environment value.
#include <stdint.h>
#include <stddef.h>
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
#define MARKER L"WXE_SELFREG_PHASE"
#define DIR L"C:\\Program Files (x86)\\MsiSelfReg"
#define DLL DIR L"\\probe.dll"
API unsigned GetFileAttributesW(const W *);
API int SetEnvironmentVariableW(const W *, const W *);
API unsigned GetEnvironmentVariableW(const W *, W *, unsigned);
API void OutputDebugStringA(const char *);
API long RegOpenKeyExW(uintptr_t, const W *, unsigned, unsigned, uintptr_t *);
API long RegQueryValueExW(uintptr_t, const W *, unsigned *, unsigned *, void *, unsigned *);
API long RegCloseKey(uintptr_t);

static W phase(void) {
    W value[2];
    return GetEnvironmentVariableW(MARKER, value, 2) == 1 && !value[1] ? value[0] : 0;
}

static int published(int expected) {
    uintptr_t key;
    long status = RegOpenKeyExW(0x80000001u, L"Software\\anyOSSelfRegProbe", 0, 1, &key);
    if (status) return !expected && (status == 2 || status == 3);
    unsigned kind = 0, data = 0, n = sizeof data;
    status = RegQueryValueExW(key, L"Ready", NULL, &kind, &data, &n);
    if (RegCloseKey(key)) return 0;
    if (!expected) return status == 2;
    return !status && kind == 4 && n == sizeof data && data == 42;
}

#if defined(PAYLOAD) || !defined(EXPECT_FAILURE)
static int payload_ready(void) {
    unsigned attributes = GetFileAttributesW(DLL);
    if (attributes == UINT32_MAX || (attributes & (16 | 0x400))) return 0;
#ifdef EXPECT_READONLY
    if (!(attributes & 1)) {
        OutputDebugStringA("self32: missing read-only attribute\n");
        return 0;
    }
    OutputDebugStringA("self32: read-only payload verified\n");
#endif
    return 1;
}
#endif

#ifdef PAYLOAD
#define E_FAIL 0x80004005u
unsigned __stdcall DllRegisterServer(void) {
    W mode = phase();
    if (!payload_ready() || !published(1) ||
        (mode != 'I' && mode != 'F')) {
        SetEnvironmentVariableW(MARKER, L"X");
        OutputDebugStringA("self32: registration out of order\n");
        return E_FAIL;
    }
    if (mode == 'F') {
        SetEnvironmentVariableW(MARKER, L"E");
        OutputDebugStringA("self32: deliberate registration failure\n");
        return E_FAIL;
    }
    OutputDebugStringA("self32: DllRegisterServer observed payload and registry\n");
    return SetEnvironmentVariableW(MARKER, L"R") ? 0 : E_FAIL;
}

unsigned __stdcall DllUnregisterServer(void) {
    if (GetFileAttributesW(DLL) == UINT32_MAX) return E_FAIL;
    OutputDebugStringA("self32: DllUnregisterServer called\n");
    return SetEnvironmentVariableW(MARKER, L"U") ? 0 : E_FAIL;
}
#else
API unsigned MsiInstallProductW(const W *, const W *);
API __declspec(noreturn) void ExitProcess(unsigned);
void mainCRTStartup(void) {
    if (GetFileAttributesW(DIR) != UINT32_MAX || !published(0)) ExitProcess(10);
#ifdef EXPECT_FAILURE
    if (!SetEnvironmentVariableW(MARKER, L"F")) ExitProcess(11);
    if (MsiInstallProductW(L"C:\\game\\self32.msi", L"") != 1603) ExitProcess(12);
    if (phase() != 'E') ExitProcess(13);
    if (GetFileAttributesW(DIR) != UINT32_MAX || !published(0)) ExitProcess(14);
    OutputDebugStringA("self32: registration rollback passed\n");
#else
    if (!SetEnvironmentVariableW(MARKER, L"I")) ExitProcess(11);
    unsigned status = MsiInstallProductW(L"C:\\game\\self32.msi", L"");
    if (status) ExitProcess(status);
    if (phase() != 'R') ExitProcess(15);
    if (!payload_ready() || !published(1)) ExitProcess(16);
    OutputDebugStringA("self32: registration passed\n");
#endif
    ExitProcess(0);
}
#endif
