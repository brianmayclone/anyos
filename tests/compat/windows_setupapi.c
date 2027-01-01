// SPDX-License-Identifier: MIT
// SetupAPI INF files as setup programs use them: reading lines, copying files
// through the queue callback and registry rows. Refused sections change nothing.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetLastError(void);
API U GetTempPathA(U, char *);
API H CreateFileA(const char *, U, U, void *, U, U, H);
API int WriteFile(H, const void *, U, U *, void *);
API int ReadFile(H, void *, U, U *, void *);
API int CloseHandle(H);
API int DeleteFileA(const char *);
API int CreateDirectoryA(const char *, void *);
API int RemoveDirectoryA(const char *);
API U GetFileAttributesA(const char *);
API long RegOpenKeyExA(H, const char *, U, U, H *);
API long RegQueryValueExA(H, const char *, U *, U *, void *, U *);
API long RegCloseKey(H);
typedef struct { void *inf, *current; U section, line; } Context;
typedef struct { const char *target, *source; U error, flags; } Paths;
typedef U(__stdcall *Callback)(void *, U, H, H);
API H SetupOpenInfFileA(const char *, const char *, U, U *);
API void SetupCloseInfFile(H);
API int SetupFindFirstLineA(H, const char *, const char *, Context *);
API int SetupFindNextLine(const Context *, Context *);
API int SetupGetLineTextA(const Context *, H, const char *, const char *, char *, U, U *);
API int SetupInstallFromInfSectionA(H, H, const char *, U, H, const char *, U, Callback, void *, H, void *);
API U SetupDefaultQueueCallbackA(void *, U, H, H);
API H SetupDiGetClassDevsA(const void *, const char *, H, U);
API int SetupDiClassGuidsFromNameA(const char *, void *, U, U *);
API int SetupDiClassGuidsFromNameW(const uint16_t *, void *, U, U *);

#define USER ((H)(intptr_t)(int32_t)0x80000001)
#define CHECK(code, test) do { if (!(test)) return (code); } while (0)
static char base[260], inf[260], source[260], made[260], target[260], text[4096], line[256];
static U used, counts[16], skip;

static void add(char *out, const char *more) {
    while (*out) ++out;
    while ((*out++ = *more++)) {}
}
static void join(char *out, const char *name) {
    *out = 0;
    add(out, base);
    add(out, name);
}
static int same(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int write(const char *path, const char *data) {
    U n = 0, done = 0;
    while (data[n]) ++n;
    H h = CreateFileA(path, 0x40000000u, 0, 0, 2, 0x80, 0);
    return h != UINTPTR_MAX && WriteFile(h, data, n, &done, 0) && CloseHandle(h) && done == n;
}
static int contains(const char *path, const char *data) {
    char got[32];
    U n = 0;
    H h = CreateFileA(path, 0x80000000u, 1, 0, 3, 0, 0);
    if (h == UINTPTR_MAX) return 0;
    int ok = ReadFile(h, got, 31, &n, 0);
    CloseHandle(h);
    got[n] = 0;
    return ok && same(got, data);
}
static int exists(const char *path) { return GetFileAttributesA(path) != UINT32_MAX; }

static U __stdcall notify(void *user, U event, H first, H second) {
    if (user != &used || event >= 16) return 0;
    ++counts[event];
    if (event == 11) { // SPFILENOTIFY_STARTCOPY
        const Paths *paths = (const Paths *)first;
        if (!same(paths->target, target) || !same(paths->source, source)) return 0;
        return skip ? skip - 1 : 1;
    }
    return SetupDefaultQueueCallbackA(0, event, first, second);
}
static int install(H h, const char *section) {
    for (U i = 0; i < 16; ++i) counts[i] = 0;
    return SetupInstallFromInfSectionA(0, h, section, 20, 0, 0, 0, notify, &used, 0, 0);
}
static int refused(H h, const char *section, U error) {
    H key;
    return !install(h, section) && GetLastError() == error && !exists(target) &&
           RegOpenKeyExA(USER, "Software\\WXESetupApi", 0, 1, &key) == 2;
}

static U probe(void) {
    CHECK(1, SetupOpenInfFileA(source, 0, 2, 0) == UINTPTR_MAX);
    CHECK(2, write(source, "first") && write(inf, "no section at all"));
    CHECK(3, SetupOpenInfFileA(inf, 0, 2, 0) == UINTPTR_MAX);
    CHECK(4, write(inf, text));
    H h = SetupOpenInfFileA(inf, 0, 2, 0);
    CHECK(5, h != UINTPTR_MAX);

    Context at, next;
    U need = 0;
    CHECK(10, SetupFindFirstLineA(h, "lines", 0, &at) &&
                  SetupGetLineTextA(&at, 0, 0, 0, line, sizeof line, &need));
    CHECK(11, same(line, "plain") && need == 6);
    CHECK(12, SetupFindNextLine(&at, &next) && SetupGetLineTextA(&next, 0, 0, 0, line, sizeof line, 0));
    CHECK(13, same(line, "a;b,Setup probe"));
    CHECK(14, SetupFindNextLine(&next, &at) && !SetupFindNextLine(&at, &next) && GetLastError() == 0xe0000102u);
    CHECK(15, SetupGetLineTextA(0, h, "Lines", "KEY", 0, 0, &need) && need == 11);
    CHECK(16, !SetupGetLineTextA(0, h, "Lines", "KEY", line, 10, 0) && GetLastError() == 122);
    CHECK(17, !SetupGetLineTextA(0, h, "Lines", "absent", line, sizeof line, 0) &&
                  GetLastError() == 0xe0000102u);
    // Numbers name directories: 10 is that of Windows, 11 that for libraries.
    CHECK(18, SetupGetLineTextA(0, h, "Numbers", "Windows", line, sizeof line, 0) &&
                  same(line, "C:\\Windows\\a.dll"));
    CHECK(19, SetupGetLineTextA(0, h, "Numbers", "System", line, sizeof line, 0) &&
                  same(line, sizeof(void *) == 8 ? "C:\\Windows\\System32\\a.dll"
                                                 : "C:\\Windows\\SysWOW64\\a.dll"));

    CHECK(20, refused(h, "Absent", 0xe0000101u));
    CHECK(21, refused(h, "Unsupported", 50));
    CHECK(22, refused(h, "Escape", 13));
    CHECK(23, refused(h, "Missing", 0xe0000101u));
    CHECK(24, !counts[1] && !counts[11]);
    skip = 1; // FILEOP_ABORT
    CHECK(25, refused(h, "Good", 995));
    skip = 3; // FILEOP_SKIP
    CHECK(26, install(h, "Good") && !exists(target) && !counts[12]);
    skip = 0;
    CHECK(30, install(h, "Good") && contains(target, "first"));
    CHECK(31, counts[1] == 1 && counts[2] == 1 && counts[3] == 1 && counts[4] == 1 &&
                  counts[11] == 1 && counts[12] == 1 && !counts[13]);
    CHECK(32, write(source, "second") && install(h, "Good") && contains(target, "second"));
    CHECK(33, write(source, "third") && install(h, "Once") && contains(target, "second"));
    H key;
    U type = 0, size = sizeof line;
    CHECK(34, !RegOpenKeyExA(USER, "Software\\WXESetupApi", 0, 1, &key));
    long error = RegQueryValueExA(key, "Name", 0, &type, line, &size);
    RegCloseKey(key);
    CHECK(35, !error && type == 1 && same(line, "Setup probe"));
    CHECK(36, install(h, "Clean") && RegOpenKeyExA(USER, "Software\\WXESetupApi", 0, 1, &key) == 2);
    CHECK(37, DeleteFileA(source) && !install(h, "Good") && counts[13] == 1 && contains(target, "second"));
    SetupCloseInfFile(h);
    CHECK(40, SetupDiGetClassDevsA(0, "WXE\\Absent", 0, 4) == UINTPTR_MAX || GetLastError() != 127);

    // Classes of devices: one identifier for a known name, none for another.
    U id[4] = {0};
    static const uint16_t net[] = {'N', 'e', 't', 0};
    CHECK(41, SetupDiClassGuidsFromNameA("display", id, 1, &need) && need == 1 && id[0] == 0x4d36e968 &&
                  id[1] == 0x11cee325 && id[2] == 0x0008c1bf && id[3] == 0x1803e12b);
    CHECK(42, SetupDiClassGuidsFromNameW(net, id, 1, &need) && need == 1 && id[0] == 0x4d36e972);
    CHECK(43, !SetupDiClassGuidsFromNameA("HIDClass", 0, 0, &need) && GetLastError() == 122 && need == 1);
    CHECK(44, SetupDiClassGuidsFromNameA("WXE Absent", id, 1, &need) && !need);
    CHECK(45, !SetupDiClassGuidsFromNameA(0, id, 1, &need) && GetLastError() == 87);
    return 0;
}

void mainCRTStartup(void) {
    U n = GetTempPathA(200, base);
    if (!n || n >= 200) ExitProcess(100);
    add(base, "wxe-setupapi\\");
    CreateDirectoryA(base, 0);
    join(inf, "probe.inf");
    join(source, "payload.bin");
    join(made, "new");
    join(target, "new\\deep\\payload.bin");
    add(text, "[Version]\r\nSignature = \"$Windows NT$\"\r\n[Strings]\r\nTitle = \"Setup probe\"\r\n"
              "[Lines]\r\nplain ; comment\r\n\"a;b\", %Title%\r\nKey = one, \"two, t\" \r\n"
              "[Numbers]\r\nWindows = %10%\\a.dll\r\nSystem = %11%\\a.dll\r\n"
              "[Good]\r\nCopyFiles = Files\r\nAddReg = Values\r\n"
              "[Once]\r\nCopyFiles = Keep\r\n[Clean]\r\nDelReg = Gone\r\n"
              "[Unsupported]\r\nCopyFiles = Files\r\nAddReg = Values\r\nDelFiles = Files\r\n"
              "[Escape]\r\nAddReg = Values\r\nCopyFiles = Outside\r\n"
              "[Missing]\r\nCopyFiles = Files, Nowhere\r\nAddReg = Values\r\n"
              "[Files]\r\npayload.bin\r\n[Keep]\r\npayload.bin,,,0x10\r\n"
              "[Outside]\r\n..\\payload.bin,payload.bin\r\n"
              "[Values]\r\nHKCU,Software\\WXESetupApi,Name,,%Title%\r\n"
              "[Gone]\r\nHKCU,Software\\WXESetupApi\r\n"
              "[SourceDisksNames]\r\n1 = \"Disk\",,0\r\n[SourceDisksFiles]\r\npayload.bin = 1\r\n"
              "[DestinationDirs]\r\nDefaultDestDir = 24,\"");
    add(text, base + 3); // below the drive
    add(text, "new\\deep\"\r\n");
    U result = probe();
    DeleteFileA(target);
    char deep[260];
    join(deep, "new\\deep");
    RemoveDirectoryA(deep);
    RemoveDirectoryA(made);
    DeleteFileA(source);
    DeleteFileA(inf);
    RemoveDirectoryA(base);
    ExitProcess(result);
}
