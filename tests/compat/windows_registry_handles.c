// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport)
API long __stdcall RegOpenKeyExW(H, const W *, unsigned, unsigned, H *);
API long __stdcall RegCloseKey(H);
API __declspec(noreturn) void __stdcall ExitProcess(unsigned);

API unsigned __stdcall GetCurrentProcessId(void);
API unsigned __stdcall GetTempFileNameW(const W *, const W *, unsigned, W *);
API H __stdcall CreateFileW(const W *, unsigned, unsigned, void *, unsigned, unsigned, H);
API int __stdcall CloseHandle(H);
API int __stdcall ReadFile(H, void *, unsigned, unsigned *, void *);
API int __stdcall WriteFile(H, const void *, unsigned, unsigned *, void *);
API int __stdcall DeleteFileW(const W *);
API long __stdcall RegSetValueExW(H, const W *, unsigned, unsigned, const void *, unsigned);
API long __stdcall RegQueryValueExW(H, const W *, unsigned *, unsigned *, void *, unsigned *);
API long __stdcall RegDeleteValueW(H, const W *);
API long __stdcall RegCreateKeyExW(H, const W *, unsigned, W *, unsigned, unsigned, void *, H *, unsigned *);
API long __stdcall RegDeleteKeyW(H, const W *);

static void check_writes(void) {
    const H user = 0x80000001u;
    const W *path = L"Software\\WXERegistryWriteProbe";
    H key;
    unsigned disposition;
    if (RegCreateKeyExW(user, path, 0, 0, 0, 3, 0, &key, &disposition) || disposition != 1)
        ExitProcess(10);
    // Keep an unrelated file at the first candidate name. A collision
    // must not truncate, modify or remove it.
    W name[260];
    unsigned id = (GetCurrentProcessId() * 40503u + 1) & 0xffff;
    if (!GetTempFileNameW(L"C:\\Windows\\Temp", L"REG", id ? id : 1, name))
        ExitProcess(11);
    H taken = CreateFileW(name, 0x40000000u, 0, 0, 1, 0, 0);
    unsigned sentinel = 0x31cde24a, count = 0;
    if (taken == (H)-1 || !WriteFile(taken, &sentinel, 4, &count, 0) || count != 4 ||
        !CloseHandle(taken)) ExitProcess(12);
    static unsigned char payload[1024], found[1024];
    for (unsigned i = 0; i < 128; ++i) {
        unsigned n = i == 0 ? 0 : i == 1 ? 508 : i == 2 ? 509 : i == 3 ? 1024 : 32;
        for (unsigned j = 0; j < n; ++j) payload[j] = (unsigned char)(i + 3*j);
        if (RegSetValueExW(key, L"Data", 0, 3, payload, n)) ExitProcess(13);
        unsigned size = sizeof found, type = 0;
        if (RegQueryValueExW(key, L"Data", 0, &type, found, &size) || type != 3 || size != n)
            ExitProcess(14);
        for (unsigned j = 0; j < n; ++j) if (found[j] != payload[j]) ExitProcess(15);
    }
    H probe = CreateFileW(name, 0x80000000u, 0, 0, 3, 0, 0);
    unsigned value = 0;
    if (probe == (H)-1 || !ReadFile(probe, &value, 4, &count, 0) || count != 4 ||
        value != sentinel || !CloseHandle(probe)) ExitProcess(17);
    if (!DeleteFileW(name) || RegDeleteValueW(key, L"Data") || RegCloseKey(key) ||
        RegDeleteKeyW(user, path)) ExitProcess(16);
}

enum { COUNT = 512 };
static H handles[COUNT];

void mainCRTStartup(void) {
    // Duplicate a read-only key. Opening an empty relative path under an
    // ordinary HKEY must return an independently closable handle.
    if (RegOpenKeyExW(0x80000001u, L"", 0, 1, &handles[0]))
        ExitProcess(1);
    for (unsigned i = 1; i < COUNT; i++) {
        if (RegOpenKeyExW(handles[0], L"", 0, 1, &handles[i]))
            ExitProcess(1000 + i);
    }
    for (unsigned i = 1; i < COUNT; i += 2) {
        if (RegCloseKey(handles[i]))
            ExitProcess(2);
    }
    for (unsigned i = 1; i < COUNT; i += 2) {
        H old = handles[i];
        if (RegOpenKeyExW(handles[i - 1], L"", 0, 1, &handles[i]) || RegCloseKey(old) != 6)
            ExitProcess(3);
        H denied;
        if (RegOpenKeyExW(handles[i], L"", 0, 2, &denied) != 5)
            ExitProcess(4);
    }
    for (unsigned i = 0; i < COUNT; i++)
        if (RegCloseKey(handles[i]) || RegCloseKey(handles[i]) != 6)
            ExitProcess(5);
    check_writes();
    ExitProcess(0);
}
