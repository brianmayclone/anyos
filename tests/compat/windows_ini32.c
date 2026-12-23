// SPDX-License-Identifier: MIT
// PE32 ANSI profile APIs. Seed a private file independently of the INI writer.
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetTempPathA(U, char *);
API U GetTempFileNameA(const char *, const char *, U, char *);
API uintptr_t CreateFileA(const char *, U, U, void *, U, U, uintptr_t);
API int WriteFile(uintptr_t, const void *, U, U *, void *);
API int CloseHandle(uintptr_t);
API int DeleteFileA(const char *);
API U GetPrivateProfileStringA(const char *, const char *, const char *, char *, U, const char *);
API U GetPrivateProfileSectionNamesA(char *, U, const char *);
API U GetPrivateProfileSectionA(const char *, char *, U, const char *);
API int WritePrivateProfileStringA(const char *, const char *, const char *, const char *);
API int WritePrivateProfileSectionA(const char *, const char *, const char *);

static char path[260], buf[128];

static void reset(void) {
    for (U i = 0; i < sizeof buf; ++i) buf[i] = '#';
}

static int match(U length, const char *expected, U size) {
    if (length != size - 1 || size > sizeof buf) return 0;
    for (U i = 0; i < size; ++i)
        if (buf[i] != expected[i]) return 0;
    return 1;
}

// A multi-string's final extra NUL is excluded from the count. The other
// terminators count, so literals include an explicit NUL after the last item.
#define MATCH(call, text) match((call), (text), sizeof(text))
#define VALUE(section, key, fallback, expected) \
    MATCH(GetPrivateProfileStringA(section, key, fallback, buf, sizeof buf, path), expected)

static U probe(void) {
    static const char seed[] =
        "[Settings]\r\n; hidden=comment\r\nTitle = \"A=B\"  \r\nMode='demo'\r\n"
        "[Other]\r\nKeep=original\r\n[List]\r\nfirst.cab,  2\r\nKey = v\r\n; note\r\nlast\r\n";
    uintptr_t h = CreateFileA(path, 0x40000000u, 0, 0, 2, 0x80, 0);
    if (h == UINTPTR_MAX) return 3;
    U written = 0;
    int ok = WriteFile(h, seed, sizeof seed - 1, &written, 0);
    if (!CloseHandle(h) || !ok || written != sizeof seed - 1) return 4;

    reset();
    if (!VALUE("Other", "missing", "fallback   ", "fallback")) return 10;
    if (!VALUE("absent", "missing", 0, "")) return 11;
    if (!VALUE("sEtTiNgS", "tItLe", "?", "A=B")) return 12;
    if (!VALUE("SETTINGS", "MODE", "?", "demo")) return 13;
    reset();
    if (!MATCH(GetPrivateProfileSectionNamesA(buf, sizeof buf, path), "Settings\0Other\0List\0"))
        return 14;
    reset();
    if (!VALUE(0, 0, "", "Settings\0Other\0List\0")) return 15;
    reset();
    if (!VALUE("Settings", 0, "", "Title\0Mode\0")) return 16;

    // Lines without '=' belong to a whole section, but are not keys.
    reset();
    if (!MATCH(GetPrivateProfileSectionA("List", buf, sizeof buf, path), "first.cab,  2\0Key=v\0last\0"))
        return 17;
    reset();
    if (!VALUE("List", 0, "", "Key\0")) return 18;

    reset();
    if (!MATCH(GetPrivateProfileStringA("Other", "Keep", "", buf, 5, path), "orig") ||
        buf[5] != '#') return 20;
    reset();
    if (GetPrivateProfileSectionNamesA(buf, 6, path) != 4 || buf[4] || buf[5] || buf[6] != '#')
        return 21;
    reset();
    if (GetPrivateProfileSectionA("Other", buf, 8, path) != 6 || buf[6] || buf[7] ||
        buf[8] != '#') return 22;
    reset();
    if (GetPrivateProfileStringA("Settings", 0, "", buf, 5, path) != 3 || buf[3] ||
        buf[4] || buf[5] != '#') return 23;

    if (!WritePrivateProfileStringA("settings", "MODE", "changed", path) ||
        !VALUE("Settings", "Mode", "", "changed")) return 30;
    if (!WritePrivateProfileStringA("Settings", "Added", "one", path) ||
        !VALUE("Settings", "Added", "", "one")) return 31;
    if (!WritePrivateProfileStringA("Settings", "Added", 0, path) ||
        !VALUE("Settings", "Added", "gone", "gone")) return 32;

    static const char replacement[] = "Size=17\0Label=a=b\0";
    if (!WritePrivateProfileSectionA("Settings", replacement, path)) return 33;
    reset();
    if (!MATCH(GetPrivateProfileSectionA("SETTINGS", buf, sizeof buf, path), replacement))
        return 34;
    if (!VALUE("Settings", "Title", "gone", "gone") ||
        !VALUE("Settings", "Mode", "gone", "gone")) return 35;
    if (!VALUE("Settings", "label", "", "a=b") ||
        !VALUE("Other", "Keep", "", "original")) return 36;
    if (!WritePrivateProfileStringA("Settings", 0, 0, path)) return 37;
    reset();
    if (!MATCH(GetPrivateProfileSectionNamesA(buf, sizeof buf, path), "Other\0List\0")) return 38;
    return 0;
}

void mainCRTStartup(void) {
    char dir[260];
    U n = GetTempPathA(sizeof dir, dir);
    if (!n || n >= sizeof dir) ExitProcess(1);
    if (!GetTempFileNameA(dir, "ini", 0, path)) ExitProcess(2);
    U result = probe();
    if (!DeleteFileA(path) && !result) result = 39;
    ExitProcess(result);
}
