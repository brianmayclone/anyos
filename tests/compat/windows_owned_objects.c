// SPDX-License-Identifier: MIT
// Named objects whose descriptor names an owner and a group, as setup programs
// use them for a lock of the whole computer, and the registry helpers of
// shlwapi. Runs as an administrator. Exit 0, or the failing line.
typedef unsigned int u32;
typedef unsigned short u16;
typedef unsigned char u8;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(u32);
API(u32) GetLastError(void);
API(int) CloseHandle(void *);
API(u32) WaitForSingleObject(void *, u32);
API(int) ReleaseMutex(void *);
API(void *) CreateMutexExW(const void *, const u16 *, u32, u32);
API(void *) OpenMutexW(u32, int, const u16 *);
API(void *) CreateEventExW(const void *, const u16 *, u32, u32);
API(void *) CreateSemaphoreExW(const void *, int, int, const u16 *, u32, u32);
API(void *) CreateFileMappingW(void *, const void *, u32, u32, u32, const u16 *);
API(int) InitializeSecurityDescriptor(void *, u32);
API(int) SetSecurityDescriptorOwner(void *, const void *, int);
API(int) SetSecurityDescriptorGroup(void *, const void *, int);
API(int) SetSecurityDescriptorDacl(void *, int, const void *, int);
API(int) MakeSelfRelativeSD(const void *, void *, u32 *);
API(long) SHSetValueW(void *, const u16 *, const u16 *, u32, const void *, u32);
API(long) SHGetValueW(void *, const u16 *, const u16 *, u32 *, void *, u32 *);
API(long) SHGetValueA(void *, const char *, const char *, u32 *, void *, u32 *);
API(long) SHDeleteValueW(void *, const u16 *, const u16 *);
API(long) SHDeleteKeyW(void *, const u16 *);
API(long) SHQueryValueExW(void *, const u16 *, u32 *, u32 *, void *, u32 *);
API(long) RegOpenKeyExW(void *, const u16 *, u32, u32, void **);
API(long) RegCloseKey(void *);

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define ADMINS 0x00000201, 5u << 24, 32, 544
#define SYSTEM 0x00000101, 5u << 24, 18
static const u32 admins[] = {ADMINS}, system[] = {SYSTEM};
// SYSTEM and administrators have full control.
static const u32 list[] = {52 << 16 | 2, 2, 20 << 16, 0x10000000, SYSTEM, 24 << 16, 0x10000000, ADMINS};

typedef struct { u32 size; const void *sd; int inherit; } Attributes;

static void objects(const void *sd) {
    Attributes sa = {sizeof sa, sd, 0};
    void *m = CreateMutexExW(&sa, L"Global\\anyOwnedMutex", 0, 0x100001);
    CHECK(m && !GetLastError());
    void *again = OpenMutexW(0x100001, 0, L"Global\\anyOwnedMutex");
    CHECK(again && !WaitForSingleObject(again, 0) && ReleaseMutex(again));
    void *e = CreateEventExW(&sa, L"Global\\anyOwnedEvent", 1, 0x100002);
    CHECK(e && WaitForSingleObject(e, 0) == 258);
    void *s = CreateSemaphoreExW(&sa, 1, 1, L"Global\\anyOwnedSemaphore", 0, 0x100002);
    CHECK(s && !WaitForSingleObject(s, 0));
    void *f = CreateFileMappingW((void *)-1, &sa, 4, 0, 4096, L"Global\\anyOwnedSection");
    CHECK(f);
    CloseHandle(m), CloseHandle(again), CloseHandle(e), CloseHandle(s), CloseHandle(f);
}

// Administrators are authenticated users, whoever uses the desktop. An
// installer opens its own event again through such a list.
static void authenticated(void) {
    static const u32 users[] = {28 << 16 | 2, 1, 20 << 16, 0x10000000, 0x00000101, 5u << 24, 11};
    u32 sd[10];
    CHECK(InitializeSecurityDescriptor(sd, 1) && SetSecurityDescriptorDacl(sd, 1, users, 0));
    Attributes sa = {sizeof sa, sd, 0};
    void *e = CreateEventExW(&sa, L"Global\\anyUsersEvent", 1, 0x1f0003);
    CHECK(e && !GetLastError());
    void *again = CreateEventExW(&sa, L"Global\\anyUsersEvent", 1, 0x1f0003);
    CHECK(again && GetLastError() == 183);
    CloseHandle(again), CloseHandle(e);
}

static void registry(void) {
    void *user = (void *)(__INTPTR_TYPE__)(int)0x80000001, *key;
    static const u16 path[] = L"Software\\anyShlwapi\\Values", text[] = L"%SystemDrive%\\x";
    u16 out[16];
    u32 type = 0, size = sizeof out, number = 42;
    CHECK(!SHSetValueW(user, path, L"Text", 2, text, sizeof text));
    CHECK(!SHSetValueW(user, path, L"Number", 4, &number, sizeof number));
    CHECK(!SHGetValueW(user, path, L"Text", &type, out, &size));
    CHECK(type == 1 && size == 10 && out[0] == 'C' && out[2] == '\\' && out[3] == 'x' && !out[4]);
    char narrow[8];
    size = sizeof narrow;
    CHECK(!SHGetValueA(user, "Software\\anyShlwapi\\Values", "Text", &type, narrow, &size));
    CHECK(type == 1 && size == 5 && narrow[0] == 'C' && narrow[3] == 'x' && !narrow[4]);
    CHECK(!RegOpenKeyExW(user, path, 0, 0x20019, &key));
    size = sizeof number, number = 0;
    CHECK(!SHQueryValueExW(key, L"Number", 0, &type, &number, &size) && type == 4 && size == 4 && number == 42);
    size = 4;
    CHECK(SHQueryValueExW(key, L"Text", 0, &type, out, &size) == 234 && size >= 10);
    CHECK(SHQueryValueExW(key, L"Missing", 0, 0, 0, 0) == 2);
    RegCloseKey(key);
    CHECK(!SHDeleteValueW(user, path, L"Number") && SHDeleteValueW(user, path, L"Number") == 2);
    CHECK(!SHDeleteKeyW(user, L"Software\\anyShlwapi"));
    CHECK(SHGetValueW(user, path, L"Text", 0, 0, 0) == 2);
}

void __stdcall start(void) {
    void *sd[5];
    u32 relative[40], size = sizeof relative;
    CHECK(InitializeSecurityDescriptor(sd, 1) && SetSecurityDescriptorOwner(sd, admins, 0) &&
          SetSecurityDescriptorGroup(sd, admins, 0) && SetSecurityDescriptorDacl(sd, 1, list, 0));
    objects(sd);
    CHECK(MakeSelfRelativeSD(sd, relative, &size));
    objects(relative);
    authenticated();
    // Nobody can give an object to somebody else.
    CHECK(SetSecurityDescriptorOwner(sd, system, 0));
    Attributes sa = {sizeof sa, sd, 0};
    CHECK(!CreateMutexExW(&sa, L"Global\\anyForeignMutex", 0, 0x100001) && GetLastError() == 1307);
    registry();
    ExitProcess(0);
}
