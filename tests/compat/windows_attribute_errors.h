// SPDX-License-Identifier: MIT
// std::filesystem checks LastError when GetFileAttributesExW returns FALSE.
// Preserve the caller's buffer and distinguish missing parents from leaves.
#pragma once
__declspec(dllimport) void __stdcall SetLastError(unsigned);
static int test_attribute_errors(void) {
    typedef int (__stdcall *Extended)(const uint16_t *, unsigned, void *);
    typedef unsigned (__stdcall *Attrs)(const void *);
    typedef uintptr_t (__stdcall *Find)(const uint16_t *, void *);
    uintptr_t module = GetModuleHandleA("kernel32.dll");
    Extended ext = GetProcAddress(module, "GetFileAttributesExW");
    Attrs ansi = GetProcAddress(module, "GetFileAttributesA");
    Attrs wide = GetProcAddress(module, "GetFileAttributesW");
    Find find = GetProcAddress(module, "FindFirstFileW");
    static const uint16_t leaf[] = L"\\\\?\\C:\\Windows\\Temp\\WXE.absent";
    static const uint16_t child[] = L"\\\\?\\C:\\Windows\\Temp\\WXE.absent\\child";
    unsigned data[148];
    data[0] = 123;
    if (!ext || !ansi || !wide || !find)
        return 0;
    SetLastError(0);
    if (ext(leaf, 0, data) || GetLastError() != 2 || data[0] != 123 ||
        ext(child, 0, data) || GetLastError() != 3 || data[0] != 123 ||
        ext(leaf, 1, data) || GetLastError() != 87 || wide(leaf) != UINT32_MAX ||
        GetLastError() != 2 || wide(child) != UINT32_MAX || GetLastError() != 3 ||
        ansi("C:\\Windows\\Temp\\WXE.absent") != UINT32_MAX || GetLastError() != 2 ||
        ansi("C:\\Windows\\Temp\\WXE.absent\\child") != UINT32_MAX || GetLastError() != 3)
        return 0;
    if (find(child, data) != UINTPTR_MAX || GetLastError() != 3 ||
        find(L"C:\\Windows\\Temp\\WXE.absent\\*", data) != UINTPTR_MAX || GetLastError() != 3 ||
        find(L"C:\\Windows\\Temp\\WXE.absent.*", data) != UINTPTR_MAX || GetLastError() != 2)
        return 0;
    return ext(L"\\\\?\\C:\\Windows\\Temp", 0, data) && (data[0] & 16);
}
