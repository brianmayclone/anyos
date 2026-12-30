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
API long __stdcall RegQueryValueW(H, const W *, W *, unsigned *);
API long __stdcall RegQueryValueA(H, const char *, char *, unsigned *);
API long __stdcall RegQueryValueExW(H, const W *, unsigned *, unsigned *, void *, unsigned *);
API long __stdcall RegDeleteValueW(H, const W *);
API long __stdcall RegCreateKeyExW(H, const W *, unsigned, W *, unsigned, unsigned, void *, H *, unsigned *);
API long __stdcall RegDeleteKeyW(H, const W *);
API long __stdcall RegDeleteKeyExW(H, const W *, unsigned, unsigned);

#ifdef _WIN64
API H CreateEventW(void *, int, int, const W *);
API unsigned WaitForSingleObject(H, unsigned);
API long RegNotifyChangeKeyValue(H, int, unsigned, H, int);
static void check_notifications(H user, const W *path, H key) {
    H event = CreateEventW(0, 0, 0, 0), watch, child;
    if (!event || RegNotifyChangeKeyValue(key, 0, 4, event, 1) != 5 ||
        RegOpenKeyExW(user, path, 0, 0x14, &watch) ||
        RegNotifyChangeKeyValue(watch, 0, 1, event, 1) ||
        RegCreateKeyExW(key, L"Child", 0, 0, 0, 3, 0, &child, 0) ||
        WaitForSingleObject(event, 0) != 0)
        ExitProcess(21);
    if (RegNotifyChangeKeyValue(watch, 0, 4, event, 1) ||
        RegSetValueExW(child, L"Data", 0, 1, L"x", 4) ||
        WaitForSingleObject(event, 0) != 258 ||
        RegSetValueExW(key, L"Data", 0, 1, L"a", 4) || WaitForSingleObject(event, 0) ||
        RegSetValueExW(key, L"Data", 0, 1, L"b", 4) || WaitForSingleObject(event, 0) != 258)
        ExitProcess(22);
    if (RegNotifyChangeKeyValue(watch, 1, 0x10000004, event, 1) ||
        RegDeleteValueW(child, L"Data") || WaitForSingleObject(event, 0) ||
        RegCloseKey(child) || RegDeleteKeyW(user, L"Software\\WXERegistryWriteProbe\\Child") ||
        RegNotifyChangeKeyValue(watch, 0, 4, event, 1) || RegCloseKey(watch) ||
        WaitForSingleObject(event, 0) || !CloseHandle(event))
        ExitProcess(23);
}
#endif
static void check_writes(void) {
    const H user = 0x80000001u;
    const W *path = L"Software\\WXERegistryWriteProbe";
    H key;
    unsigned disposition;
    if (RegCreateKeyExW(user, path, 0, 0, 0, 7, 0, &key, &disposition) || disposition != 1)
        ExitProcess(10);
    // Attributes without a descriptor, as .NET passes them. One is refused.
    void *attributes[3] = {0};
    H again;
    if (RegCreateKeyExW(user, path, 0, 0, 0, 7, attributes, &again, &disposition) || disposition != 2 || RegCloseKey(again)) {
        RegDeleteKeyW(user, path); // or the next run finds it
        ExitProcess(24);
    }
    attributes[1] = attributes;
    if (!RegCreateKeyExW(user, path, 0, 0, 0, 7, attributes, &again, &disposition)) ExitProcess(25);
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
    W wide[4] = {7, 7, 7, 7};
    char narrow[4] = {8, 8, 8, 8};
    unsigned bytes = sizeof wide;
    if (RegQueryValueW(key, 0, wide, &bytes) || bytes != 2 || wide[0] || wide[1] != 7 ||
        RegQueryValueW(key, L"Missing", 0, &bytes) != 2 ||
        RegSetValueExW(key, 0, 0, 1, L"abc", 8) ||
        RegQueryValueW(user, path, 0, &bytes) || bytes != 8)
        ExitProcess(18);
    bytes = 4;
    if (RegQueryValueW(key, L"", wide, &bytes) != 234 || bytes != 8 ||
        RegQueryValueW(user, path, wide, &bytes) || bytes != 8 || wide[2] != 'c' || wide[3])
        ExitProcess(19);
    bytes = sizeof narrow;
    if (RegQueryValueA(key, 0, narrow, &bytes) || bytes != 4 ||
        narrow[0] != 'a' || narrow[2] != 'c' || narrow[3] || RegDeleteValueW(key, 0))
        ExitProcess(20);
#ifdef _WIN64
    check_notifications(user, path, key);
#endif
    if (!DeleteFileW(name) || RegDeleteValueW(key, L"Data") || RegCloseKey(key) ||
        RegDeleteKeyW(user, path)) ExitProcess(16);
}

// A key opened below a handle of the other registry view is the one that a
// direct open in that view finds.
static void check_views(void) {
    const H machine = 0x80000002u;
    const W *name = L"WXEViewProbe", *path = L"Software\\WXEViewProbe";
    H software, wide, narrow, direct;
    unsigned value = 64, size = 4;
    if (RegOpenKeyExW(machine, L"Software", 0, 0x100 | 0x20019, &software) ||
        RegCreateKeyExW(software, name, 0, 0, 0, 0x100 | 6, 0, &wide, 0) ||
        RegSetValueExW(wide, L"Bits", 0, 4, &value, 4) ||
        RegCreateKeyExW(software, name, 0, 0, 0, 0x200 | 7, 0, &narrow, 0) ||
        RegQueryValueExW(narrow, L"Bits", 0, 0, &value, &size) != 2)
        ExitProcess(30);
    value = 32;
    if (RegSetValueExW(narrow, L"Bits", 0, 4, &value, 4) ||
        RegOpenKeyExW(machine, path, 0, 0x100 | 1, &direct))
        ExitProcess(31);
    for (unsigned view = 64;; view = 32) {
        size = 4;
        if (RegQueryValueExW(direct, L"Bits", 0, 0, &value, &size) || value != view || RegCloseKey(direct))
            ExitProcess(view);
        if (view == 32) break;
        if (RegOpenKeyExW(machine, path, 0, 0x200 | 1, &direct)) ExitProcess(33);
    }
    // The deletion takes a whole access mask and uses the view in it.
    if (RegDeleteKeyExW(machine, path, 0x300, 0) != 87 || RegDeleteKeyExW(machine, path, 0x100, 1) != 87 ||
        RegDeleteKeyExW(machine, path, 0x2011f, 0) || RegOpenKeyExW(machine, path, 0, 0x101, &direct) != 2 ||
        RegDeleteKeyExW(machine, path, 0x200, 0) ||
        RegCloseKey(wide) || RegCloseKey(narrow) || RegCloseKey(software)) ExitProcess(34);
}

// Wow6432Node is the 32-bit view under another name, for both architectures.
static void check_wow64_node(void) {
    const H machine = 0x80000002u;
    static const W *const plain[] = {L"Software\\WXENodeProbe", L"Software\\Classes\\WXENodeProbe"};
    static const W *const node[] = {L"Software\\Wow6432Node\\WXENodeProbe",
                                    L"Software\\Classes\\WOW6432NODE\\WXENodeProbe"};
    for (unsigned i = 0; i < 2; ++i) {
        H key, seen;
        unsigned value = 32 + i, size = 4, disposition = 0;
        // Written through the view, read through the name.
        if (RegCreateKeyExW(machine, plain[i], 0, 0, 0, 0x200 | 6, 0, &key, &disposition) || disposition != 1 ||
            RegSetValueExW(key, L"Bits", 0, 4, &value, 4) || RegCloseKey(key) ||
            RegOpenKeyExW(machine, node[i], 0, 1, &seen))
            ExitProcess(40 + i);
        value = 0;
        if (RegQueryValueExW(seen, L"Bits", 0, 0, &value, &size) || value != 32 + i || RegCloseKey(seen))
            ExitProcess(42 + i);
        if (RegOpenKeyExW(machine, plain[i], 0, 0x100 | 1, &seen) != 2) ExitProcess(44 + i);
        if (RegDeleteKeyExW(machine, node[i], 0, 0) || RegOpenKeyExW(machine, plain[i], 0, 0x200 | 1, &seen) != 2)
            ExitProcess(46 + i);
        // The other way round. A 32-bit program needs no flag.
        value = 64 + i;
        if (RegCreateKeyExW(machine, node[i], 0, 0, 0, 0x100 | 6, 0, &key, &disposition) || disposition != 1 ||
            RegSetValueExW(key, L"Bits", 0, 4, &value, 4) || RegCloseKey(key) ||
            RegOpenKeyExW(machine, plain[i], 0, sizeof(void *) == 4 ? 1 : 0x200 | 1, &seen))
            ExitProcess(48 + i);
        size = 4;
        if (RegQueryValueExW(seen, L"Bits", 0, 0, &value, &size) || value != 64 + i || RegCloseKey(seen) ||
            RegDeleteKeyExW(machine, plain[i], 0x200, 0)) ExitProcess(50 + i);
    }
    H key;
    if (RegOpenKeyExW(machine, L"Software\\Wow6432NodeX", 0, 1, &key) != 2) ExitProcess(52);
}

enum { COUNT = 5000 }; // Office publishes with thousands of open keys.
static H handles[COUNT];

void mainCRTStartup(void) {
    // Duplicate a read-only key. Opening an empty relative path under an
    // ordinary HKEY must return an independently closable handle.
    if (RegOpenKeyExW(0x80000001u, L"", 0, 1, &handles[0]))
        ExitProcess(1);
    // An account that is new has the key for its own classes.
    H classes;
    if (RegOpenKeyExW(0x80000001u, L"Software\\Classes", 0, 0x2001f, &classes) || RegCloseKey(classes))
        ExitProcess(6);
    for (unsigned i = 1; i < COUNT; i++) {
        if (RegOpenKeyExW(handles[0], L"", 0, 1, &handles[i]))
            ExitProcess(1000 + i);
    }
    // Handles are multiples of four, and their two low bits have no meaning.
    for (unsigned i = 0; i < COUNT; i++)
        if (handles[i] & 3) ExitProcess(4);
    H tagged;
    if (RegOpenKeyExW(handles[1] | 1, L"", 0, 1, &tagged) || RegCloseKey(tagged | 2) || RegCloseKey(tagged) != 6)
        ExitProcess(5);
    for (unsigned i = 1; i < COUNT; i += 2) {
        if (RegCloseKey(handles[i]))
            ExitProcess(2);
    }
    for (unsigned i = 1; i < COUNT; i += 2) {
        H old = handles[i];
        if (RegOpenKeyExW(handles[i - 1], L"", 0, 1, &handles[i]) || RegCloseKey(old) != 6)
            ExitProcess(3);
        // The key decides about the rights, not the handle it is opened from.
        H writable;
        if (RegOpenKeyExW(handles[i], L"", 0, 2, &writable) || RegCloseKey(writable))
            ExitProcess(4);
    }
    for (unsigned i = 0; i < COUNT; i++)
        if (RegCloseKey(handles[i]) || RegCloseKey(handles[i]) != 6)
            ExitProcess(5);
    check_writes();
    check_views();
    check_wow64_node();
    ExitProcess(0);
}
