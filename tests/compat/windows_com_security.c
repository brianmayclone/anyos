// SPDX-License-Identifier: MIT
// CoInitializeSecurity as services and their clients call it: privacy,
// cloaking and an access list. The list decides about other processes, which
// PE32 can already try with a class of a second process. Exit 0, or the line.
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef __UINTPTR_TYPE__ H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(u32);
API(u16 *) GetCommandLineW(void);
API(u32) GetModuleFileNameW(H, u16 *, u32);
API(int) CreateProcessW(const u16 *, u16 *, void *, void *, int, u32, void *, const u16 *, void *, void *);
API(u32) WaitForSingleObject(H, u32);
API(int) GetExitCodeProcess(H, u32 *);
API(H) CreateEventW(void *, int, int, const u16 *);
API(int) SetEvent(H);
API(int) PeekMessageW(void *, H, u32, u32, u32);
API(int) InitializeSecurityDescriptor(void *, u32);
API(int) SetSecurityDescriptorDacl(void *, int, void *, int);
API(int) SetSecurityDescriptorOwner(void *, void *, int);
API(int) SetSecurityDescriptorGroup(void *, void *, int);
API(int) InitializeAcl(void *, u32, u32);
API(int) AddAccessAllowedAce(void *, u32, u32, void *);
API(int) AddAccessDeniedAce(void *, u32, u32, void *);
API(u32) CoInitializeEx(void *, u32);
API(u32) CoInitializeSecurity(void *, int, void *, void *, u32, u32, void *, u32, void *);
API(u32) CoRegisterClassObject(const void *, void *, u32, u32, u32 *);
API(u32) CoRevokeClassObject(u32);
API(u32) CoGetClassObject(const void *, u32, void *, const void *, void **);

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static u8 everyone[12] = {1, 1, 0, 0, 0, 0, 0, 1};
static u8 admins[16] = {1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0};
static u8 stranger[12] = {1, 1, 0, 0, 0, 0, 0, 5, 7}; // ANONYMOUS LOGON
static u8 descriptor[64] __attribute__((aligned(8)));
static u8 list[128] __attribute__((aligned(4)));
static void describe(void) {
    CHECK(InitializeSecurityDescriptor(descriptor, 1) && InitializeAcl(list, sizeof list, 2));
    CHECK(SetSecurityDescriptorDacl(descriptor, 1, list, 0));
}
static void owned(void) {
    CHECK(SetSecurityDescriptorOwner(descriptor, admins, 0) && SetSecurityDescriptorGroup(descriptor, admins, 0));
}
static u32 server_security(void) {
    return CoInitializeSecurity(descriptor, -1, 0, 0, 6, 2, 0, 0x40, 0);
}

static const u8 cls[16] = {0x31, 0xc5, 0x0b, 0x6e, 0x11, 0x22, 0x33, 0x44, 0x80, 1, 2, 3, 4, 5, 6, 7};
static const u8 unknown[16] = {[8] = 0xc0, [15] = 0x46}, factory[16] = {1, [8] = 0xc0, [15] = 0x46};
static int same(const u8 *a, const u8 *b) {
    for (int i = 0; i < 16; ++i) if (a[i] != b[i]) return 0;
    return 1;
}
typedef struct { const void *const *vt; } Object;
static u32 __stdcall query(Object *o, const u8 *iid, void **out) {
    *out = same(iid, unknown) || same(iid, factory) ? o : 0;
    return *out ? 0 : 0x80004002u;
}
static u32 __stdcall count(Object *o) { return (void)o, 2; }
static u32 __stdcall create(Object *o, void *outer, const u8 *iid, void **out) { return (void)outer, query(o, iid, out); }
static u32 __stdcall lock(Object *o, int on) { return (void)o, (void)on, 0; }
static const void *const methods[] = {query, count, count, create, lock};

static void serve(int refuse) {
    H ready = CreateEventW(0, 0, 0, L"WxeComReady"), done = CreateEventW(0, 0, 0, L"WxeComDone");
    static Object object = {methods};
    u8 message[64];
    u32 cookie;
    CHECK(!CoInitializeEx(0, 2));
    describe();
    owned();
    CHECK(refuse ? AddAccessDeniedAce(list, 2, 3, everyone) && AddAccessAllowedAce(list, 2, 3, everyone)
                 : AddAccessAllowedAce(list, 2, 3, everyone));
    CHECK(!server_security() && !CoRegisterClassObject(cls, &object, 4, 1, &cookie) && SetEvent(ready));
    while (WaitForSingleObject(done, 1)) PeekMessageW(message, 0, 0, 0, 1);
    CHECK(!CoRevokeClassObject(cookie));
    ExitProcess(0);
}
#ifdef _M_IX86
static u32 activate(void) {
    void *f = 0, *object = 0;
    u32 hr = CoGetClassObject(cls, 4, 0, factory, &f);
    if (hr) return hr;
    const void *const *vt = *(const void *const **)f;
    hr = ((u32 (__stdcall *)(void *, void *, const u8 *, void **))vt[3])(f, 0, unknown, &object);
    if (object) ((u32 (__stdcall *)(void *))(*(const void *const **)object)[2])(object);
    ((u32 (__stdcall *)(void *))vt[2])(f);
    return hr;
}
static void ask(u16 mode, u32 want) {
    H ready = CreateEventW(0, 0, 0, L"WxeComReady"), done = CreateEventW(0, 0, 0, L"WxeComDone"), process[4] = {0};
    static u16 image[300], line[] = L"cs server x";
    H startup[17] = {68};
    u32 code = 99;
    line[10] = mode;
    CHECK(GetModuleFileNameW(0, image, 300));
    CHECK(CreateProcessW(image, line, 0, 0, 0, 0, 0, 0, startup, process));
    CHECK(!WaitForSingleObject(ready, 15000));
    u32 hr = activate();
    CHECK(SetEvent(done) && !WaitForSingleObject(process[0], 15000) && GetExitCodeProcess(process[0], &code));
    if (code) ExitProcess(1000 + code);
    CHECK(hr == want);
}
#endif
void __stdcall start(void) {
    // The program's own path can stand before the arguments.
    static const u16 role[] = L"server ";
    const u16 *end = GetCommandLineW();
    u32 length = 0, match = 0;
    while (*end) ++end, ++length;
    while (length > 8 && match < 7 && end[(int)match - 8] == role[match]) ++match;
    if (match == 7) serve(end[-1] == 'n');
    CHECK(!CoInitializeEx(0, 2));
    // Unknown levels and options that nothing here keeps
    CHECK(CoInitializeSecurity(0, -1, 0, 0, 7, 3, 0, 0, 0) == 0x80070057u);
    CHECK(CoInitializeSecurity(0, -1, 0, 0, 6, 3, 0, 0x60, 0) == 0x80070057u); // both kinds of cloaking
    CHECK(CoInitializeSecurity(0, -1, 0, 0, 6, 3, 0, 0x1000, 0) == 0x80004001u);
    // A descriptor needs an owner and a group.
    describe();
    CHECK(server_security() == 0x80070057u);
    CHECK(AddAccessAllowedAce(list, 2, 3, stranger));
    // The client's call. Nothing above has set the policy.
    CHECK(!CoInitializeSecurity(0, -1, 0, 0, 6, 3, 0, 0x40, 0));
    owned();
    CHECK(server_security() == 0x80010119u); // RPC_E_TOO_LATE
#ifdef _M_IX86
    ask('y', 0);
    ask('n', 0x80070005u);
#endif
    ExitProcess(0);
}
