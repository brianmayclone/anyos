// SPDX-License-Identifier: MIT
// Run from drive C on a personal test account. Expect WXE2298Root and
// WXE2298Programs in Applications, never WXE2298Hidden. Launch Root last:
// /remove checks all three links and removes the fixture before exit 2298.
#include <stddef.h>
#include <stdint.h>
typedef unsigned U;
typedef wchar_t W;
typedef struct { uint8_t bytes[16]; } Guid;
#define API(type) __declspec(dllimport) type __stdcall
API(U) GetModuleFileNameW(uintptr_t, W *, U);
API(const W *) GetCommandLineW(void);
API(U) GetFileAttributesW(const W *);
API(U) GetLastError(void);
API(int) CreateDirectoryW(const W *, void *);
API(int) RemoveDirectoryW(const W *);
API(int) DeleteFileW(const W *);
API(int) SHGetFolderPathW(uintptr_t, U, uintptr_t, U, W *);
API(int) CoInitializeEx(void *, U);
API(int) CoCreateInstance(const Guid *, void *, U, const Guid *, void **);
API(void) CoUninitialize(void);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define METHOD(obj, slot, ...) ((int (__stdcall *)(void *, ##__VA_ARGS__))(*(void ***)(obj))[slot])
static const Guid cls = {{1, 0x14, 2, [8] = 0xc0, [15] = 0x46}};
static const Guid wide = {{0xf9, 0x14, 2, [8] = 0xc0, [15] = 0x46}};
static const Guid persist = {{0x0b, 1, [8] = 0xc0, [15] = 0x46}};
static W program[260], menu[260], sibling[260], paths[3][260];
static const W *const args[] = {L"/remove", L"/programs", L"/hidden"};

static int equal(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}

static void join(W *out, const W *dir, const W *leaf) {
    U n = 0;
    while (*dir && n < 259) out[n++] = *dir++;
    CHECK(!*dir && n && n < 259);
    out[n++] = '\\';
    while (*leaf && n < 259) out[n++] = *leaf++;
    CHECK(!*leaf);
    out[n] = 0;
}

static int absent(const W *path) {
    return GetFileAttributesW(path) == ~0u && GetLastError() == 2;
}

static void shortcut(U i, int save) {
    void *link, *file;
    CHECK(!CoCreateInstance(&cls, 0, 1, &wide, &link));
    CHECK(!METHOD(link, 0, const Guid *, void **)(link, &persist, &file));
    if (save) {
        CHECK(!METHOD(link, 20, const W *)(link, program));
        CHECK(!METHOD(link, 11, const W *)(link, args[i]));
        CHECK(!METHOD(file, 6, const W *, int)(file, paths[i], 1));
    } else {
        W target[260], argument[64];
        CHECK(!METHOD(file, 5, const W *, U)(file, paths[i], 0));
        CHECK(!METHOD(link, 3, W *, int, void *, U)(link, target, 260, 0, 0));
        CHECK(!METHOD(link, 10, W *, int)(link, argument, 64));
        CHECK(equal(program, target) && equal(args[i], argument));
    }
    METHOD(file, 2)(file);
    CHECK(!METHOD(link, 2)(link));
}

void mainCRTStartup(void) {
    U n = GetModuleFileNameW(0, program, 260);
    CHECK(n && n < 260 && (program[0] == 'C' || program[0] == 'c') && program[1] == ':');
    const W *arg = GetCommandLineW();
    int quoted = 0;
    while (*arg && (quoted || *arg != ' ')) {
        if (*arg == '"') quoted = !quoted;
        ++arg;
    }
    while (*arg == ' ') ++arg;
    if (equal(arg, args[1])) ExitProcess(2297);
    if (equal(arg, args[2])) ExitProcess(2296);
    CHECK(!*arg || equal(arg, args[0]));
    CHECK(CoInitializeEx(0, 2) >= 0);
    CHECK(!SHGetFolderPathW(0, 11, 0, 0, menu)); // CSIDL_STARTMENU
    CHECK(!equal(menu, L"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu"));
    join(sibling, menu, L"WXE2298Sibling");
    join(paths[0], menu, L"WXE2298Root.lnk");
    join(paths[1], menu, L"Programs\\WXE2298Programs.lnk");
    join(paths[2], sibling, L"WXE2298Hidden.lnk");
    if (!*arg) {
        CHECK(absent(paths[0]) && absent(paths[1]) && absent(sibling));
        CHECK(CreateDirectoryW(sibling, 0));
        for (U i = 0; i < 3; ++i) shortcut(i, 1);
    }
    // Reload with fresh COM objects before reporting success or deleting.
    for (U i = 0; i < 3; ++i) shortcut(i, 0);
    if (*arg) {
        for (U i = 0; i < 3; ++i) CHECK(DeleteFileW(paths[i]) && absent(paths[i]));
        CHECK(RemoveDirectoryW(sibling) && absent(sibling));
    }
    CoUninitialize();
    ExitProcess(*arg ? 2298 : 0);
}
