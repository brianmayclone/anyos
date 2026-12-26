// SPDX-License-Identifier: MIT
// A class whose servers take one client each (REGCLS_SINGLEUSE). Every request
// starts a server of its own, also while the earlier ones still run.
// Exit 0, or the line that failed.
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned u32;
typedef void *H;
#define STD __stdcall
#define API(t) __declspec(dllimport) t STD
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
API(void) ExitProcess(u32);
API(u32) GetLastError(void);
API(u32) GetModuleFileNameW(H, u16 *, u32);
API(const u16 *) GetCommandLineW(void);
API(H) CreateEventW(void *, int, int, const u16 *);
API(int) SetEvent(H);
API(int) ResetEvent(H);
API(H) CreateSemaphoreW(void *, long, long, const u16 *);
API(int) ReleaseSemaphore(H, long, long *);
API(u32) WaitForSingleObject(H, u32);
API(long) RegCreateKeyExW(H, const u16 *, u32, u16 *, u32, u32, void *, H *, u32 *);
API(long) RegSetValueExW(H, const u16 *, u32, u32, const void *, u32);
API(long) RegCloseKey(H);
API(u32) CoInitializeEx(void *, u32);
API(void) CoUninitialize(void);
API(u32) CoRegisterClassObject(const void *, void *, u32, u32, u32 *);
API(u32) CoRevokeClassObject(u32);
API(u32) CoGetClassObject(const void *, u32, void *, const void *, void **);

typedef struct Object { const H *vt; } Object;
enum { SERVERS = 3 };
// {7C1E57A0-0003-4B2D-9A3F-010203040520}
static const u8 class[16] = {0xa0, 0x57, 0x1e, 0x7c, 3, 0, 0x2d, 0x4b, 0x9a, 0x3f, 1, 2, 3, 4, 5, 0x20};
static const u8 unknown[16] = {[8] = 0xc0, [15] = 0x46}, factory_id[16] = {1, [8] = 0xc0, [15] = 0x46};

static int same(const u8 *a, const u8 *b) {
    for (int i = 0; i < 16; ++i)
        if (a[i] != b[i]) return 0;
    return 1;
}
static u32 STD f_query(Object *f, const void *iid, void **out) {
    *out = same(iid, unknown) || same(iid, factory_id) ? f : 0;
    return *out ? 0 : 0x80004002u;
}
static u32 STD f_refs(Object *f) { (void)f; return 2; }
static u32 STD f_create(Object *f, void *outer, const void *iid, void **out) {
    (void)f, (void)outer, (void)iid;
    *out = 0;
    return 0x80004001u;
}
static u32 STD f_lock(Object *f, int on) { (void)f, (void)on; return 0; }
static const H factory_vt[] = {(H)f_query, (H)f_refs, (H)f_refs, (H)f_create, (H)f_lock};
static Object factory = {factory_vt};

static void serve(H started, H end) {
    u32 cookie, again;
    CHECK(!CoInitializeEx(0, 0));
    CHECK(!CoRegisterClassObject(class, &factory, 4, 0, &cookie));
    CHECK(ReleaseSemaphore(started, 1, 0));
    CHECK(!WaitForSingleObject(end, 60000));
    // Whoever registers the class again is there for another client.
    CHECK(!CoRegisterClassObject(class, &factory, 4, 0, &again) && again != cookie);
    CHECK(!CoRevokeClassObject(again) && !CoRevokeClassObject(cookie));
    CoUninitialize();
    CHECK(ReleaseSemaphore(started, 1, 0));
    ExitProcess(0);
}
void STD start(void) {
    H started = CreateSemaphoreW(0, 0, 100, L"WxeSingleUseStarted"), end = CreateEventW(0, 1, 0, L"WxeSingleUseEnd"), key;
    CHECK(started && end);
    for (const u16 *t = GetCommandLineW(); *t; ++t)
        if (t[0] == '-' && t[1] == 'E' && t[2] == 'm') serve(started, end);
    ResetEvent(end);
    static u16 command[340] = {'"'};
    u32 n = 1 + GetModuleFileNameW(0, command + 1, 300);
    command[n++] = '"';
    CHECK(!RegCreateKeyExW((H)(__INTPTR_TYPE__)(int)0x80000000u, L"CLSID\\{7C1E57A0-0003-4B2D-9A3F-010203040520}\\LocalServer32",
                           0, 0, 0, 0x20006, 0, &key, 0));
    CHECK(!RegSetValueExW(key, 0, 0, 1, command, 2 * n + 2) && !RegCloseKey(key));

    CHECK(!CoInitializeEx(0, 0));
    Object *held[SERVERS];
    for (int i = 0; i < SERVERS; ++i) {
        CHECK(!CoGetClassObject(class, 4, 0, factory_id, (void **)&held[i]) && held[i]);
        CHECK(!WaitForSingleObject(started, 5000)); // by a server of its own,
        CHECK(WaitForSingleObject(started, 300));   // and by no second one
        for (int k = 0; k < i; ++k) CHECK(held[k] != held[i]);
    }
    for (int i = 0; i < SERVERS; ++i) ((u32(STD *)(void *))held[i]->vt[2])(held[i]);
    SetEvent(end);
    for (int i = 0; i < SERVERS; ++i) CHECK(!WaitForSingleObject(started, 20000)); // all ended well
    CoUninitialize();
    ExitProcess(0);
}
