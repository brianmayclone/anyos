// SPDX-License-Identifier: MIT
// Functions that 32-bit setup programs look up by name or number, and the
// path of system programs that they start. Exit code 0 or the failed line.
#include <stdint.h>
typedef unsigned U;
typedef uint16_t W;
#define API __declspec(dllimport)
#define CALL __stdcall
API U CALL LoadLibraryA(const char *);
API void *CALL GetProcAddress(U, const char *);
API U CALL WinExec(const char *, U);
API int CALL CreateProcessA(const char *, char *, void *, void *, int, U, void *, const char *, void *, U *);
API U CALL WaitForSingleObject(U, U);
API int CALL GetExitCodeProcess(U, U *);
API int CALL CloseHandle(U);
API U CALL GetLastError(void);
API __declspec(noreturn) void CALL ExitProcess(U);

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define GET(type, module, name) type name = (type)GetProcAddress(module, #name); CHECK(name)
typedef U(CALL *F0)(void);
typedef U(CALL *F1)(U);
typedef U(CALL *F2)(U, U);
typedef U(CALL *F3)(U, U, U);
typedef U(CALL *F4)(U, U, U, U);
#define P(x) ((U)(uintptr_t)(x))

static U run(const char *text, U *code) {
    static U startup[17] = {68}, process[4];
    static char line[128];
    U n = 0;
    do line[n] = text[n]; while (text[n++]);
    if (!CreateProcessA(0, line, 0, 0, 0, 0, 0, 0, startup, process)) return GetLastError();
    U waited = WaitForSingleObject(process[0], 20000);
    int ok = GetExitCodeProcess(process[0], code);
    CloseHandle(process[0]);
    CloseHandle(process[1]);
    return waited || !ok ? 1 : 0;
}

static U languages;
static int CALL language(U module, U type, U name, W id, U data) {
    (void)module, (void)name;
    if (type == 10 && id == 0x407) languages += data;
    return 1;
}

void mainCRTStartup(void) {
    U msi = LoadLibraryA("msi.dll"), common = LoadLibraryA("comctl32"), gdi = LoadLibraryA("gdi32.dll");
    U reg = LoadLibraryA("advapi32.dll"), rpc = LoadLibraryA("rpcrt4.dll");
    CHECK(msi && common && msi != common && gdi && reg && rpc);
    // The same number means different functions in different libraries.
    void *controls = GetProcAddress(common, (const char *)17);
    CHECK(controls && controls == GetProcAddress(common, "InitCommonControls"));
    CHECK(GetProcAddress(msi, (const char *)17) == GetProcAddress(msi, "MsiCreateRecord"));
    ((void(CALL *)(void))controls)();
    static const uint8_t numbers[] = {18, 48, 50, 53, 57, 61, 63, 75, 77, 114, 119, 121, 122, 134, 138,
                                      140, 142, 143, 148, 149, 158, 161, 163, 166, 167, 168, 170, 189, 206};
    for (U i = 0; i < sizeof numbers; ++i) CHECK(GetProcAddress(msi, (const char *)(uintptr_t)numbers[i]));

    GET(F1, msi, MsiCreateRecord);
    GET(F3, msi, MsiRecordSetInteger);
    GET(F3, msi, MsiRecordSetStringA);
    GET(F2, msi, MsiRecordDataSize);
    GET(F2, msi, MsiRecordIsNull);
    GET(F4, msi, MsiFormatRecordA);
    GET(F0, msi, MsiCloseAllHandles);
    U record = MsiCreateRecord(3), size = 32;
    char text[32];
    CHECK(record && !MsiRecordSetInteger(record, 1, 42) && !MsiRecordSetStringA(record, 2, P("abcde")));
    CHECK(MsiRecordDataSize(record, 1) == 4 && MsiRecordDataSize(record, 2) == 5);
    CHECK(MsiRecordIsNull(record, 3) && !MsiRecordDataSize(record, 3));
    CHECK(!MsiRecordSetStringA(record, 0, P("[2]-[1]")));
    CHECK(!MsiFormatRecordA(0, record, P(text), P(&size)) && size == 8);
    CHECK(text[0] == 'a' && text[5] == '-' && text[7] == '2' && !text[8]);
    CHECK(MsiCloseAllHandles() == 1 && !MsiCloseAllHandles());

    GET(F3, reg, RegConnectRegistryA);
    U key = 0;
    CHECK(!RegConnectRegistryA(0, 0x80000002u, P(&key)) && key == 0x80000002u);
    CHECK(RegConnectRegistryA(P("\\\\nowhere"), 0x80000002u, P(&key)) == 53);
    GET(F1, rpc, NdrProxyErrorHandler);
    CHECK(NdrProxyErrorHandler(5) == 0x80070005u && NdrProxyErrorHandler(0xc0000005u) == 0xc0000005u);
    GET(F2, gdi, SelectClipRgn);
    CHECK(!SelectClipRgn(0, 0));

    // File functions of 16-bit Windows, volume names, resource languages
    U kernel = LoadLibraryA("kernel32.dll");
    GET(F2, kernel, _lcreat);
    GET(F2, kernel, _lopen);
    GET(F3, kernel, _lwrite);
    GET(F3, kernel, _lread);
    GET(F3, kernel, _llseek);
    GET(F1, kernel, _lclose);
    U file = _lcreat(P("C:\\setup32.tmp"), 0);
    CHECK(file != ~0u && _lwrite(file, P("0123456789"), 10) == 10 && !_lclose(file));
    file = _lopen(P("C:\\setup32.tmp"), 0);
    CHECK(file != ~0u && _llseek(file, (U)-4, 2) == 6 && _lread(file, P(text), 32) == 4 && text[0] == '6');
    // Archives set all three times. Only two of them can be stored.
    GET(F4, kernel, SetFileTime);
    GET(F4, kernel, GetFileTime);
    U writable = _lopen(P("C:\\setup32.tmp"), 2), stamp[2] = {0x256d4000, 0x01bf53eb}, read[2] = {0, 0};
    CHECK(SetFileTime(writable, P(stamp), P(stamp), P(stamp)) && GetFileTime(writable, 0, 0, P(read)));
    CHECK(read[0] == stamp[0] && read[1] == stamp[1]);
    CHECK(!SetFileTime(writable, P(stamp), 0, 0) && GetLastError() == 50 && !_lclose(writable));
    CHECK(_lwrite(file, P("x"), 1) == ~0u && !_lclose(file) && _lopen(P("C:\\setup32.no"), 0) == ~0u);
    GET(F1, kernel, DeleteFileA);
    CHECK(DeleteFileA(P("C:\\setup32.tmp")));
    typedef U(CALL * F8)(U, U, U, U, U, U, U, U);
    GET(F8, kernel, GetVolumeInformationA);
    U longest = 0;
    CHECK(GetVolumeInformationA(P("C:\\"), 0, 0, 0, P(&longest), 0, P(text), 32) && longest == 255 && text[0]);
    typedef U(CALL * F5)(U, U, U, U, U);
    GET(F5, kernel, EnumResourceLanguagesA);
    CHECK(!EnumResourceLanguagesA(0, 16, 999, P(language), 0) && !languages);
    CHECK(EnumResourceLanguagesA(0, 10, 7, P(language), 5) && languages == 5);
    CHECK(EnumResourceLanguagesA(0, 10, P("Named"), P(language), 7) && languages == 12);

    // /y is not supported. The quiet program reports that and shows nothing.
    U code = 0;
    CHECK(!run("C:\\Windows\\System32\\msiexec.exe /qn /y", &code) && code == 120);
    // Command line, missing library and missing function, without a message.
    CHECK(!run("regsvr32.exe /s", &code) && code == 1);
    CHECK(!run("C:\\Windows\\System32\\regsvr32.exe /s C:\\missing.dll", &code) && code == 3);
    CHECK(!run("C:\\Windows\\SysWOW64\\regsvr32.exe /u /s kernel32.dll", &code) && code == 4);
    CHECK(!run("\"C:\\Windows\\SysWOW64\\msiexec.exe\" /qn /i C:\\missing.msi", &code) && code == 1619);
    CHECK(!run("msiexec /qn /x {00000000-0000-0000-0000-000000000001}", &code) && code == 1605);
    CHECK(WinExec("msiexec /qn /y", 0) > 31);
    CHECK(WinExec("C:\\no such program.exe", 1) == 2);
    ExitProcess(0);
}
