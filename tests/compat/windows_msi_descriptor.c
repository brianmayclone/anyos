// SPDX-License-Identifier: MIT
// Components that Windows Installer registers in the registry: descriptors,
// qualified components and key paths. Needs an administrator. Exits with 0.
#include <stdint.h>
#define IMPORT __declspec(dllimport)
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
IMPORT U MsiProvideComponentW(const W *, const W *, const W *, int, W *, U *);
IMPORT U MsiProvideComponentFromDescriptorW(const W *, W *, U *, U *);
IMPORT U MsiProvideQualifiedComponentW(const W *, const W *, int, W *, U *);
IMPORT U MsiProvideQualifiedComponentA(const char *, const char *, int, char *, U *);
IMPORT U MsiProvideQualifiedComponentExW(const W *, const W *, int, const W *, U, U, W *, U *);
IMPORT int MsiGetComponentPathW(const W *, const W *, W *, U *);
IMPORT int RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
IMPORT int RegSetValueExW(H, const W *, U, U, const void *, U);
IMPORT int RegDeleteKeyW(H, const W *);
IMPORT int RegCloseKey(H);
IMPORT __declspec(noreturn) void ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

#define DATA L"Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\UserData\\S-1-5-18\\"
#define PRODUCT L"{01234567-89AB-CDEF-0123-456789ABCDEF}"
#define COMPONENT L"{11111111-2222-3333-4444-555555555555}"
#define DIRECTORY L"{11111111-2222-3333-4444-555555555556}"
#define GROUP L"{0F0F0F0F-1111-2222-3333-444444444444}"
#define GROUP_A "{0F0F0F0F-1111-2222-3333-444444444444}"
#define PACKED_PRODUCT L"76543210BA98FEDC1032547698BADCFE"
#define PACKED_COMPONENT L"11111111222233334444555555555555"
#define PACKED_DIRECTORY L"11111111222233334444555555555565"
#define PACKED_GROUP L"F0F0F0F0111122223333444444444444"
static U length(const W *s) { U n = 0; while (s[n]) ++n; return n; }
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
// Four words of the packed form, lowest digit first, five digits of base 85.
static W *digits(W *out, const W *packed) {
    static const char set[] = "!$%&'()*+,-.0123456789=?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[]^_`abcdefghijklmnopqrstuvwxyz{}~";
    for (int word = 0; word < 4; ++word) {
        U value = 0;
        for (int i = 7; i >= 0; --i) {
            W c = packed[8 * word + i];
            value = value << 4 | (U)(c > '9' ? c - 'A' + 10 : c - '0');
        }
        for (int i = 0; i < 5; ++i, value /= 85) *out++ = (W)set[value % 85];
    }
    return out;
}
static W *append(W *out, const W *text) {
    while (*text) *out++ = *text++;
    return out;
}
static void set(const W *path, const W *name, U type, const W *value, U units) {
    H key;
    CHECK(1, !RegCreateKeyExW(0x80000002u, path, 0, 0, 0, 2, 0, &key, 0));
    CHECK(2, !RegSetValueExW(key, name, 0, type, value, 2 * units) && !RegCloseKey(key));
}

void mainCRTStartup(void) {
    static const W file[] = L"C:\\Windows\\System32\\kernel32.dll", folder[] = L"C:\\Windows\\";
    static W list[256], members[64];
    W path[260];
    U size, used;
    set(DATA L"Components\\" PACKED_COMPONENT, PACKED_PRODUCT, 1, file, length(file) + 1);
    set(DATA L"Components\\" PACKED_DIRECTORY, PACKED_PRODUCT, 1, folder, length(folder) + 1);
    *digits(members, PACKED_DIRECTORY) = 0;
    set(DATA L"Products\\" PACKED_PRODUCT L"\\Features", L"Lone", 1, members, 21);
    // One qualifier with a component, one with the only one of a feature.
    W *end = digits(append(digits(list, PACKED_PRODUCT), L"Main>"), PACKED_COMPONENT);
    U first = (U)(end - list);
    end = append(end, L"data");
    end[1] = 0;
    set(L"Software\\Classes\\Installer\\Components\\" PACKED_GROUP, L"1031", 7, list, (U)(end - list) + 2);

    CHECK(10, (size = 260, !MsiProvideQualifiedComponentW(GROUP, L"1031", 0, path, &size)));
    CHECK(11, same(path, file) && size == length(file));
    CHECK(12, (size = 5, MsiProvideQualifiedComponentW(GROUP, L"1031", -1, path, &size) == 234) && size == length(file));
    CHECK(13, (size = 260, !MsiProvideQualifiedComponentExW(GROUP, L"1031", -1, PRODUCT, 0, 0, path, &size)) &&
              same(path, file));
    CHECK(14, MsiProvideQualifiedComponentExW(GROUP, L"1031", -1, COMPONENT, 0, 0, path, &size) != 0);
    CHECK(15, MsiProvideQualifiedComponentW(GROUP, L"1033", 0, 0, 0) != 0);
    CHECK(16, MsiProvideQualifiedComponentW(L"{0}", L"1031", 0, 0, 0) == 87);
    CHECK(17, (size = 260, !MsiProvideComponentFromDescriptorW(list, path, &size, &used)) && used == first &&
              same(path, file));
    append(digits(list, PACKED_PRODUCT), L"Lone<-x")[0] = 0;
    CHECK(18, (size = 260, !MsiProvideComponentFromDescriptorW(list, path, &size, &used)) && used == 25 &&
              same(path, folder));
    append(digits(list, PACKED_PRODUCT), L"None<")[0] = 0;
    CHECK(19, MsiProvideComponentFromDescriptorW(list, path, &size, &used) == 87 &&
              MsiProvideComponentFromDescriptorW(L"short", path, &size, &used) == 87);
    char narrow[260];
    CHECK(24, (size = 260, !MsiProvideQualifiedComponentA(GROUP_A, "1031", 0, narrow, &size)) &&
              size == length(file) && !narrow[size] && narrow[0] == 'C' && narrow[size - 1] == (char)file[size - 1]);
    CHECK(25, (size = 5, MsiProvideQualifiedComponentA(GROUP_A, "1031", -1, narrow, &size) == 234) &&
              size == length(file));
    CHECK(26, MsiProvideQualifiedComponentA(GROUP_A, "1033", 0, narrow, &size) != 0);
    CHECK(20, (size = 260, !MsiProvideComponentW(PRODUCT, L"Main", COMPONENT, 0, path, &size)) && same(path, file));
    CHECK(21, (size = 260, MsiGetComponentPathW(PRODUCT, COMPONENT, path, &size) == 3) && same(path, file));
    // The file is gone, and nothing can bring it back.
    static const W gone[] = L"C:\\Windows\\wxe-no-such-file.dll";
    set(DATA L"Components\\" PACKED_COMPONENT, PACKED_PRODUCT, 1, gone, length(gone) + 1);
    CHECK(22, MsiProvideComponentW(PRODUCT, L"Main", COMPONENT, 0, 0, 0) == 1612 &&
              MsiProvideComponentW(PRODUCT, L"Main", COMPONENT, -1, 0, 0) == 2 &&
              !MsiProvideComponentW(PRODUCT, L"Main", COMPONENT, -2, 0, 0));
    CHECK(23, MsiGetComponentPathW(PRODUCT, COMPONENT, 0, 0) == 2);
    static const W *const keys[] = {
        DATA L"Components\\" PACKED_COMPONENT, DATA L"Components\\" PACKED_DIRECTORY,
        DATA L"Products\\" PACKED_PRODUCT L"\\Features", DATA L"Products\\" PACKED_PRODUCT,
        (L"Software\\Classes\\Installer\\Components\\" PACKED_GROUP)};
    for (U i = 0; i < 5; ++i) CHECK(30 + i, !RegDeleteKeyW(0x80000002u, keys[i]));
    ExitProcess(0);
}
