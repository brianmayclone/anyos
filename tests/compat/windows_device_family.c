// SPDX-License-Identifier: MIT
// RtlGetDeviceFamilyInfoEnum: a desktop, with the version RtlGetVersion gives.
// Every output is optional. Exit 0 or the failing line.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
__declspec(noreturn) API(void) ExitProcess(U);
API(uintptr_t) GetModuleHandleW(const uint16_t *);
API(void *) GetProcAddress(uintptr_t, const char *);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)

void mainCRTStartup(void) {
    uintptr_t ntdll = GetModuleHandleW(u"ntdll.dll");
    CHECK(ntdll);
    void(__stdcall *info)(uint64_t *, U *, U *) = GetProcAddress(ntdll, "RtlGetDeviceFamilyInfoEnum");
    U(__stdcall *system)(U *) = GetProcAddress(ntdll, "RtlGetVersion");
    CHECK(info && system);
    static U os[69] = {sizeof os};
    uint64_t version = 0;
    U family = 0, form = 0;
    CHECK(!system(os));
    info(&version, &family, &form);
    CHECK(family == 3 && form == 3);
    CHECK(version >> 48 == os[1] && (version >> 32 & 0xffff) == os[2] && (version >> 16 & 0xffff) == (os[3] & 0xffff));
    info(0, 0, 0);
    ExitProcess(0);
}
