// SPDX-License-Identifier: MIT
// A delay-loaded application can disable input methods before creating UI.
static int test_ime(void) {
#ifdef _WIN64
    uintptr_t imm = LoadLibraryA("imm32.dll");
    uintptr_t kernel = LoadLibraryA("kernel32.dll");
#else
    uint32_t imm = GetModuleHandleA("imm32.dll");
    uint32_t kernel = GetModuleHandleA("kernel32.dll");
#endif
    int (__stdcall *is_ime)(uintptr_t) = GetProcAddress(imm, "ImmIsIME");
    if (!is_ime || is_ime(0x04070407) || is_ime(0x04090409) || is_ime(0)) return 0;
    int (__stdcall *disable)(unsigned) = GetProcAddress(imm, "ImmDisableIME");
    unsigned (__stdcall *tid)(void) = GetProcAddress(kernel, "GetCurrentThreadId");
    return disable && tid && disable(0) && disable(tid()) && disable(~0u) &&
           !disable(~1u) && GetLastError() == 87;
}
