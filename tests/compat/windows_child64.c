// SPDX-License-Identifier: MIT
// Called by the i386 probe through CreateProcessW. The x64 launch path
// must establish its own stack and GS-relative TEB.
#include <stdint.h>
__declspec(dllimport) void ExitProcess(uint32_t);
__declspec(dllimport) uint32_t GetCurrentProcessId(void);
__declspec(dllimport) int IsWow64Process(uintptr_t, int *);

__declspec(dllimport) long RegGetValueW(uintptr_t, const uint16_t *, const uint16_t *, unsigned, unsigned *,
                                        void *, unsigned *);
__declspec(dllimport) long RegOpenKeyExW(uintptr_t, const uint16_t *, unsigned, unsigned, uintptr_t *);
__declspec(dllimport) long RegSetValueExW(uintptr_t, const uint16_t *, unsigned, unsigned, const void *,
                                          unsigned);
__declspec(dllimport) long RegCloseKey(uintptr_t);
void mainCRTStartup(void) {
    uintptr_t h, root = (uintptr_t)(int32_t)0x80000001u;
    unsigned n = 4, value = 0;
    const uint16_t *path = L"Software\\WXE Test\\MixedABI";
    if (RegGetValueW(root, path, L"number", 16, 0, &value, &n) || value != 0x10203040 || n != 4 ||
        RegOpenKeyExW(root, path, 0, 2, &h) || RegSetValueExW(h, L"Reply", 0, 1, L"OK", 6) || RegCloseKey(h))
        ExitProcess(61);
    path = L"Software\\WXE Test\\MixedABI\\SESSION";
    if (RegGetValueW(root, path, L"nonce", 16, 0, &value, &n) || value != 0x10203040 || n != 4 ||
        RegOpenKeyExW(root, path, 0, 2, &h) || RegSetValueExW(h, L"Response", 0, 1, L"OK", 6) ||
        RegCloseKey(h))
        ExitProcess(62);
    uint64_t pid;
    unsigned short selector;
    int wow = 1;
    __asm__ volatile("movq %%gs:0x40,%0" : "=r"(pid));
    __asm__ volatile("movw %%cs,%0" : "=r"(selector));
    ExitProcess(selector == 0x2b && pid == GetCurrentProcessId() && IsWow64Process(UINTPTR_MAX, &wow) && !wow
                    ? 64
                    : 1);
}
