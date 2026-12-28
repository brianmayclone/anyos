// SPDX-License-Identifier: MIT
// PE32+: file types as an object, icon places, access list entries, binding
// texts, class stand-ins and requests for devices that are not there.
// Exit code 0, or the number of the failed check.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { U a; W b, c; uint8_t d[8]; } Guid;
typedef struct { U rights, mode, inheritance; void *multiple; U operation, form, type; const uint8_t *sid; } Entry;
#define API __declspec(dllimport)
API void ExitProcess(U);
API W *ILCreateFromPathW(const W *);
API int ILIsParent(const W *, const W *, int);
API W *ILFindChild(const W *, const W *);
API int ILIsEqual(const W *, const W *);
API U SHRestricted(U);
API long SHGetImageList(int, const Guid *, void **);
API U GetLastError(void);
API void *LocalFree(void *);
API long RegCreateKeyExW(H, const W *, U, const W *, U, U, const void *, H *, U *);
API long RegSetValueExW(H, const W *, U, U, const void *, U);
API long RegSetValueA(H, const char *, U, const char *, U);
API long RegGetValueW(H, const W *, const W *, U, U *, void *, U *);
API long RegDeleteTreeW(H, const W *);
API long RegCloseKey(H);
API U GetExplicitEntriesFromAclW(const void *, U *, Entry **);
API int LogonUserW(const W *, const W *, const W *, U, U, H *);
API U EnableTraceEx2(uint64_t, const void *, U, uint8_t, uint64_t, uint64_t, U, const void *);
API U AssocCreate(Guid, const Guid *, void **);
API int PathParseIconLocationW(W *);
API U CoInternetIsFeatureEnabled(U, U);
API U CoInternetSetFeatureEnabled(U, U, int);
API int UuidEqual(const void *, const void *, U *);
API int UuidCompare(const void *, const void *, U *);
API U RpcStringBindingParseW(const W *, W **, W **, W **, W **, W **);
API U RpcStringFreeW(W **);
API U RpcNetworkIsProtseqValidW(const W *);
API U CoTreatAsClass(const Guid *, const Guid *);
API U CoGetTreatAsClass(const Guid *, Guid *);
API U HWND_UserSize(U *, U, H *);
API uint8_t *HWND_UserMarshal(U *, uint8_t *, H *);
API uint8_t *HWND_UserUnmarshal(U *, uint8_t *, H *);
API U DsGetSiteNameW(const W *, W **);
API U waveInOpen(H *, U, const void *, H, H, U);
API U mciSendStringW(const W *, W *, U, H);
#define CHECK(code, what) do { if (!(what)) ExitProcess(code); } while (0)
#define CALL(object, index, ...) ((U (*)(void *, ##__VA_ARGS__))(*(void *const *const *)(object))[index])
static int equal(const W *a, const W *b) {
    while (a && *a && *a == *b) ++a, ++b;
    return a && *a == *b;
}
static int same(const void *a, const void *b, U n) {
    const uint8_t *x = a, *y = b;
    while (n && *x == *y) ++x, ++y, --n;
    return !n;
}
static const H USER = (H)(intptr_t)(int32_t)0x80000001u;
// Libraries for parts of Windows that anyOS does not have. The program would
// not even start if one of them were missing.
API U WscGetSecurityProviderHealth(U, U *);
API U DsClientMakeSpnForTargetServerW(const W *, const W *, U *, W *);
API U DavInvalidateCache(const W *);
API U SrpGetEnterpriseIds(H, U *, const W **, U *);
API U GetStorageDependencyInformation(H, U, U, void *, U *);
API U CreateInteractionContext(H *);
API U MFCreateSensorActivityMonitor(void *, void **);
API int GetStandardColorSpaceProfileW(const W *, U, W *, U *);
API U CredUIPromptForWindowsCredentialsW(const void *, U, U *, const void *, U, void **, U *, int *, U);
API U MoInitMediaType(void *, U);
API U MoFreeMediaType(void *);
static void optional_libraries(void) {
    W name[16];
    U n = 7, health = 9, package = 0, one[2] = {0};
    H handle = 5;
    void *blob = name;
    struct { U ids[8]; int flags[2]; U sample, format[4]; void *owner; U bytes; uint8_t *data; } type;
    CHECK(60, WscGetSecurityProviderHealth(4, &health) == 1 && health == 2);
    CHECK(61, DsClientMakeSpnForTargetServerW(L"HTTP", L"server", &n, name) == 111 && n == 12);
    CHECK(62, !DsClientMakeSpnForTargetServerW(L"HTTP", L"server", &n, name) && equal(name, L"HTTP/server") && n == 12);
    CHECK(63, DavInvalidateCache(L"http://server/x") == 87 && !SrpGetEnterpriseIds(0, &n, NULL, &health) && !n && !health);
    CHECK(64, GetStorageDependencyInformation(4, 0, 8, one, NULL) == 0xc03a0015u);
    CHECK(65, CreateInteractionContext(&handle) >> 31 && !handle && MFCreateSensorActivityMonitor(NULL, &blob) >> 31 && !blob);
    CHECK(66, !GetStandardColorSpaceProfileW(NULL, 0x73524742, name, &n) && GetLastError() == 2015);
    CHECK(67, CredUIPromptForWindowsCredentialsW(NULL, 0, &package, NULL, 0, &blob, &n, NULL, 0) == 50 && !blob && !n);
    CHECK(68, !MoInitMediaType(&type, 40) && type.bytes == 40 && type.data && !type.owner);
    type.data[39] = 1;
    CHECK(69, !MoFreeMediaType(&type) && !type.data && !type.bytes && !MoInitMediaType(&type, 0) && !type.data);
}
// SHELL32 by ordinal
static void item_lists(void) {
    W *folder = ILCreateFromPathW(L"C:\\Windows"), *file = ILCreateFromPathW(L"c:\\WINDOWS\\System32\\kernel32.dll"), *list = NULL;
    static const Guid lists = {0x46eb5926, 0x582e, 0x4017, {0x9f, 0xdf, 0xe8, 0x99, 0x8d, 0xaa, 9, 0x50}};
    CHECK(70, folder && file && ILIsParent(folder, file, 0) && !ILIsParent(folder, file, 1) && !ILIsParent(file, folder, 0));
    CHECK(71, ILFindChild(folder, file) > file && !ILFindChild(file, folder) && !ILIsEqual(folder, file));
    CHECK(72, (list = ILCreateFromPathW(L"C:\\WINDOWS")) && ILIsEqual(folder, list) && !SHRestricted(1));
    void *images = NULL;
    CHECK(73, !SHGetImageList(1, &lists, &images) && images);
}
void mainCRTStartup(void) {
    // ---- file types ----
    static const Guid query_class = {0xa07034fd, 0x6caa, 0x4954, {0xac, 0x3f, 0x97, 0xa2, 0x72, 0x16, 0xf9, 0x8a}},
                      query_id = {0xc46ca590, 0x3c3f, 0x11d2, {0xbe, 0xe6, 0, 0, 0xf8, 5, 0xca, 0x57}};
    void *types = NULL;
    H key;
    W text[260];
    U size = 260, kind = 0;
    CHECK(1, !RegSetValueA(USER, "Software\\Classes\\.wxesmall", 1, "WxeSmall.File", 0));
    CHECK(2, !RegSetValueA(USER, "Software\\Classes\\WxeSmall.File", 1, "Small file", 0));
    CHECK(3, !RegSetValueA(USER, "Software\\Classes\\WxeSmall.File\\shell\\open\\command", 1, "\"C:\\Small\\small.exe\" \"%1\"", 0));
    CHECK(4, AssocCreate(query_id, &query_id, &types) == 0x80040111u && !types);
    CHECK(5, !AssocCreate(query_class, &query_id, &types) && types);
    CHECK(6, !CALL(types, 3, U, const W *, H, H)(types, 0, L".wxesmall", 0, 0));
    CHECK(7, !CALL(types, 4, U, U, const W *, W *, U *)(types, 0, 2, L"open", text, &size) && equal(text, L"C:\\Small\\small.exe"));
    CHECK(8, !CALL(types, 5, U, U, const W *, H *)(types, 0, 3, NULL, &key) && key);
    size = sizeof text;
    CHECK(9, !RegGetValueW(key, NULL, NULL, 2, &kind, text, &size) && equal(text, L"Small file"));
    RegCloseKey(key);
    CHECK(10, !CALL(types, 2)(types));
    RegDeleteTreeW(USER, L"Software\\Classes\\.wxesmall"), RegDeleteTreeW(USER, L"Software\\Classes\\WxeSmall.File");
    W place[] = L" \"C:\\a b\\x.dll\",-12", plain[] = L"C:\\x.ico";
    CHECK(11, PathParseIconLocationW(place) == -12 && equal(place, L"C:\\a b\\x.dll"));
    CHECK(12, !PathParseIconLocationW(plain) && equal(plain, L"C:\\x.ico"));
    CHECK(13, CoInternetIsFeatureEnabled(5, 2) == 1 && !CoInternetSetFeatureEnabled(5, 2, 1) && !CoInternetIsFeatureEnabled(5, 2));
    CHECK(14, !CoInternetSetFeatureEnabled(5, 2, 0) && CoInternetIsFeatureEnabled(5, 2) == 1 && CoInternetIsFeatureEnabled(28, 2) >> 31);
    // ---- access lists: everyone may read, the system may not, one inherited entry ----
    static const U list[] = {2 | 68u << 16, 3, 0x140001, 0x20019, 0x101, 1u << 24, 0, // denied to S-1-1-0
                             0x140300, 0xf003f, 0x101, 5u << 24, 18,                  // allowed to S-1-5-18
                             0x141000, 0x20019, 0x101, 1u << 24, 0};                  // inherited
    Entry *entries;
    U count;
    CHECK(20, !GetExplicitEntriesFromAclW(list, &count, &entries) && count == 2 && entries);
    CHECK(21, entries[0].mode == 3 && entries[0].rights == 0x20019 && same(entries[0].sid, list + 4, 12));
    CHECK(22, entries[1].mode == 1 && entries[1].inheritance == 3 && same(entries[1].sid, list + 9, 12) && !LocalFree(entries));
    static const U broken[] = {2 | 28u << 16, 1, 0x400000, 1, 0x101, 1u << 24, 0};
    CHECK(23, GetExplicitEntriesFromAclW(broken, &count, &entries) == 1336 && !entries && !count);
    CHECK(24, !GetExplicitEntriesFromAclW(NULL, &count, &entries) && !count);
    H token = 5;
    CHECK(25, !LogonUserW(L"anna", NULL, L"x", 2, 0, &token) && !token && GetLastError() == 50);
    CHECK(26, EnableTraceEx2(0, &query_id, 1, 5, 0, 0, 0, NULL) == 4201);
    // ---- binding texts and identifiers ----
    W *part[5];
    U status;
    CHECK(30, !RpcStringBindingParseW(L"ncacn_np:server[\\\\pipe\\\\x,Security=1]", part, part + 1, part + 2, part + 3, part + 4));
    CHECK(31, !*part[0] && equal(part[1], L"ncacn_np") && equal(part[2], L"server") && equal(part[3], L"\\pipe\\x") && equal(part[4], L"Security=1"));
    for (U i = 0; i < 5; ++i) CHECK(32, !RpcStringFreeW(part + i) && !part[i]);
    CHECK(33, !RpcStringBindingParseW(L"ncalrpc:[endpoint=Small]", NULL, NULL, NULL, part, NULL) && equal(part[0], L"Small"));
    RpcStringFreeW(part);
    CHECK(34, RpcStringBindingParseW(L"nothing", NULL, NULL, NULL, part, NULL) == 1700 && !part[0]);
    CHECK(35, !RpcNetworkIsProtseqValidW(L"ncalrpc") && RpcNetworkIsProtseqValidW(L"ncacn_np") == 1703 && RpcNetworkIsProtseqValidW(L"x") == 1704);
    CHECK(36, UuidEqual(&query_id, &query_id, &status) && !status && UuidCompare(&query_class, &query_id, &status) == -1);
    // ---- classes and windows ----
    static const Guid old = {0x5a3c1d10, 0x77e2, 0x4b1f, {0x9a, 1, 2, 3, 4, 5, 6, 7}}, next = {0x5a3c1d11, 0x77e2, 0x4b1f, {0x9a, 1, 2, 3, 4, 5, 6, 7}};
    static const W own[] = L"Software\\Classes\\CLSID\\{5A3C1D10-77E2-4B1F-9A01-020304050607}";
    Guid now;
    CHECK(40, CoTreatAsClass(&old, &next) == 0x80040154u);
    CHECK(41, !RegCreateKeyExW(USER, own, 0, NULL, 0, 0x2001f, NULL, &key, NULL) && !RegCloseKey(key));
    status = CoTreatAsClass(&old, &next); // the merged view may only be writable for an administrator
    if (!status) {
        CHECK(42, !CoGetTreatAsClass(&old, &now) && same(&now, &next, 16));
        CHECK(43, !CoTreatAsClass(&old, &old) && CoGetTreatAsClass(&old, &now) == 1 && same(&now, &old, 16));
    } else {
        CHECK(44, status == 0x80040151u);
    }
    RegDeleteTreeW(USER, own);
    H window = 0x1234, back = 0;
    uint8_t wire[16];
    U flags = 0;
    CHECK(45, HWND_UserSize(&flags, 0, &window) == 8 && HWND_UserMarshal(&flags, wire, &window) == wire + 8);
    CHECK(46, HWND_UserUnmarshal(&flags, wire, &back) == wire + 8 && back == window);
    // ---- not there ----
    W *site = text;
    CHECK(50, DsGetSiteNameW(NULL, &site) == 1919 && !site);
    CHECK(51, waveInOpen(&key, 0, NULL, 0, 0, 0) == 2 && mciSendStringW(L"open cdaudio", text, 260, 0) == 306 && !*text);
    optional_libraries();
    item_lists();
    ExitProcess(0);
}
