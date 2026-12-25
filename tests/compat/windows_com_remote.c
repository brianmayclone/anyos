// SPDX-License-Identifier: MIT
// An object in another process: LocalServer32 starts this program again as
// the server. Arguments: "sta" puts the server into an apartment with a
// message loop, "other" uses the program of the other width as the server
// (a file name that ends in 1.exe or 2.exe). Exit 0, or the line that failed.
#include "windows_com_calc.h"
API(u32) CoInitializeEx(void *, u32);
API(void) CoUninitialize(void);
API(u32) CoRegisterPSClsid(const void *, const void *);
API(u32) CoRegisterClassObject(const void *, void *, u32, u32, u32 *);
API(u32) CoRevokeClassObject(u32);
API(u32) CoCreateInstance(const void *, void *, u32, const void *, void **);
API(u32) CoSetProxyBlanket(void *, u32, u32, u16 *, u32, u32, void *, u32);
API(u32) CoQueryProxyBlanket(void *, u32 *, u32 *, u16 **, u32 *, u32 *, void **, u32 *);
API(u32) CoImpersonateClient(void);
API(int) OpenThreadToken(H, u32, int, H *);
API(int) DuplicateTokenEx(H, u32, void *, u32, u32, H *);
API(u32) CoRevertToSelf(void);
API(u32) CoGetCallContext(const void *, void **);
API(u32) CoGetClassObject(const void *, u32, void *, const void *, void **);
API(long) RegCreateKeyExW(H, const u16 *, u32, u16 *, u32, u32, void *, H *, u32 *);
API(long) RegSetValueExW(H, const u16 *, u32, u32, const void *, u32);
API(long) RegCloseKey(H);
API(u32) GetModuleFileNameW(H, u16 *, u32);
API(const u16 *) GetCommandLineW(void);
API(H) CreateEventW(void *, int, int, const u16 *);
API(int) SetEvent(H);
API(int) ResetEvent(H);
API(int) CloseHandle(H);
API(u32) GetLastError(void);
API(int) CreateProcessW(const u16 *, u16 *, void *, void *, int, u32, void *, const u16 *, void *, void *);
API(u32) WaitForSingleObject(H, u32);
API(u32) MsgWaitForMultipleObjects(u32, const H *, int, u32, u32);
API(int) PeekMessageW(void *, H, u32, u32, u32);
API(long) DispatchMessageW(const void *);

// {7C1E57A0-0003-4B2D-9A3F-01020304050s}, one class for each kind of server
static u8 served[16] = {0xa0, 0x57, 0x1e, 0x7c, 3, 0, 0x2d, 0x4b, 0x9a, 0x3f, 1, 2, 3, 4, 5, 0};
static const u8 class_factory[16] = {1, [8] = 0xc0, [15] = 0x46};
static const u8 other_iid[16] = {0x99, 1, 2, 3};

static int has(const u16 *text, const char *word) {
    for (; *text; ++text) {
        int i = 0;
        while (word[i] && text[i] == (u8)word[i]) ++i;
        if (!word[i]) return 1;
    }
    return 0;
}
static u32 STD f_query(Object *f, const void *iid, void **out) {
    *out = 0;
    if (!same(iid, unknown) && !same(iid, class_factory)) return 0x80004002u;
    *out = f;
    return 0;
}
static u32 STD f_refs(Object *f) { (void)f; return 1; }
static u32 STD f_create(Object *f, void *outer, const void *iid, void **out) {
    (void)f;
    return outer ? 0x80040110u : s_query(&server, iid, out);
}
static int locks;
static u32 STD f_lock(Object *f, int on) { (void)f; locks += on ? 1 : -1; return 0; }
static const H factory_vt[] = {(H)f_query, (H)f_refs, (H)f_refs, (H)f_create, (H)f_lock};
static Object class_object = {factory_vt};

static void use_proxies(void) {
    void *factory;
    u32 cookie;
    CHECK(!NdrDllGetClassObject(class, psfactory, &factory, files, class, factory_space));
    CHECK(!CoRegisterClassObject(class, factory, 1, 1, &cookie) && !CoRegisterPSClsid(calc, class) &&
          !CoRegisterPSClsid(host, class));
}
static const u8 server_security[16] = {0x3e, 1, [8] = 0xc0, [15] = 0x46};
// What the client allows: 1 to identify it, 2 to act for it, 0 for an error
static int impersonate(void) {
    Object *call;
    H token = 0, copy = 0;
    if (CoGetCallContext(server_security, (void **)&call) || CALL(call, 6, (void *))) return 0;
    if (CoImpersonateClient() || CALL(call, 6, (void *)) != 1) return 0;
    if (!OpenThreadToken((H)-2, 0xf01ff, 1, &token)) return 0; // TOKEN_ALL_ACCESS
    const int acting = DuplicateTokenEx(token, 0xf01ff, 0, 0, 1, &copy); // to a primary token
    if (!acting && GetLastError() != 1346) return 0;
    if (acting) CloseHandle(copy);
    CloseHandle(token);
    if ( CoRevertToSelf() || CALL(call, 6, (void *))) return 0;
    RELEASE(call);
    return 1 + acting;
}
// A call runs when the program takes a message, not when it looks for one.
static int looks(H done) {
    int refs = server.refs, held = locks;
    u32 message[16];
    WaitForSingleObject(done, 2);
    CHECK(!PeekMessageW(message, 0, 0x100, 0x108, 1)); // only keys
    CHECK(!PeekMessageW(message, 0, 0, 0, 1u << 16 | 1)); // PM_QS_INPUT: only input
    int waits = PeekMessageW(message, 0, 0, 0, 0);
    CHECK(server.refs == refs && locks == held);
    return waits;
}
static void serve(int sta, H done) {
    during_use = impersonate;
    u32 cookie;
    CHECK(!CoInitializeEx(0, sta ? 2 : 0));
    use_proxies();
    CHECK(!CoRegisterClassObject(served, &class_object, 4, 1, &cookie));
    // Until a client has come and nobody holds the object or the server
    int waited = 0;
    for (int turn = 0, used = 0; turn < 3000 && !(used && server.refs == 1 && !locks); ++turn) {
        u8 message[64];
        if (sta) {
            waited |= looks(done);
            if (!waited) MsgWaitForMultipleObjects(0, 0, 0, 1, 0x4ff);
            while (PeekMessageW(message, 0, 0, 0, 1)) DispatchMessageW(message);
        } else WaitForSingleObject(done, 10);
        used |= server.refs > 1;
    }
    CHECK(server.refs == 1 && !locks && waited == sta);
    CHECK(!CoRevokeClassObject(cookie));
    CoUninitialize();
    SetEvent(done);
    ExitProcess(0);
}

static void key_name(u16 *out) {
    static const char *const format = "CLSID\\{7C1E57A0-0003-4B2D-9A3F-01020304050#}\\LocalServer32";
    int i = 0;
    for (; format[i]; ++i) out[i] = format[i] == '#' ? (u16)('0' + served[15]) : (u8)format[i];
    out[i] = 0;
}
void __stdcall start(void) {
    const u16 *line = GetCommandLineW();
    int sta = has(line, " sta"), other = has(line, " other");
    served[15] = (u8)(1 + sta + 2 * other);
    set_offsets();
    H done = CreateEventW(0, 1, 0, L"WxeComRemoteDone");
    CHECK(done);
    if (has(line, "-Embedding")) {
        if (has(line, " class3")) served[15] = 3;
        if (has(line, " class4")) served[15] = 4;
        serve(sta, done);
    }

    ResetEvent(done);
    static u16 key[80], command[340] = {'"'};
    H opened;
    u32 n = 1 + GetModuleFileNameW(0, command + 1, 300);
    if (other) command[n - 5] ^= '1' ^ '2';
    command[n++] = '"';
    if (sta) for (const char *t = " sta"; *t; ++t) command[n++] = (u8)*t;
    if (other) for (const char *t = sta ? " class4" : " class3"; *t; ++t) command[n++] = (u8)*t;
    key_name(key);
    CHECK(!RegCreateKeyExW((H)(__INTPTR_TYPE__)(int)0x80000000u, key, 0, 0, 0, 0x20006, 0, &opened, 0));
    CHECK(!RegSetValueExW(opened, 0, 0, 1, command, 2 * n + 2) && !RegCloseKey(opened));

    CHECK(!CoInitializeEx(0, sta ? 2 : 0));
    use_proxies();
    Object *factory, *object, *identity, *second;
    if (has(line, " abandon")) { // holds an object and a lock until its end
        CHECK(!CoGetClassObject(served, 4, 0, class_factory, (void **)&factory) && !CALL(factory, 4, (void *, int), 1));
        CHECK(!CALL(factory, 3, (void *, void *, const void *, void **), 0, calc, (void **)&object));
        ExitProcess(0);
    }
    static u16 again[400];
    static struct { u32 size; H more[16]; } startup = {.size = sizeof(H) == 8 ? 104 : 68};
    static struct { H process, thread; u32 ids[2]; } made;
    for (n = 0; line[n] && n < 380; ++n) again[n] = line[n];
    for (const char *t = " abandon"; *t; ++t) again[n++] = (u8)*t;
    CHECK(CreateProcessW(0, again, 0, 0, 0, 0, 0, 0, &startup, &made));
    CHECK(!WaitForSingleObject(made.process, 20000) && CloseHandle(made.process) && CloseHandle(made.thread));
    CHECK(!WaitForSingleObject(done, 15000)); // the server noticed, and ended
    WaitForSingleObject(done, 0);
    ResetEvent(done);

    CHECK(CoCreateInstance(other_iid, 0, 4, unknown, (void **)&object) == 0x80040154u && !object);
    CHECK(!CoGetClassObject(served, 4, 0, class_factory, (void **)&factory));
    CHECK(!CALL(factory, 4, (void *, int), 1));
    CHECK(CALL(factory, 3, (void *, void *, const void *, void **), 0, other_iid, (void **)&object) == 0x80004002u);
    CHECK(!CALL(factory, 3, (void *, void *, const void *, void **), 0, calc, (void **)&object) && object);
    CHECK(server.refs == 1 && !server.calls); // not the object of this process

    int sum = 0;
    CHECK(!CALL(object, 3, (void *, int, int, int *), 40, 2, &sum) && sum == 42);
    n = 0;
    CHECK(CALL(object, 4, (void *, const u16 *, u32 *), L"Visual", &n) == 1 && n == 6);
    double y = 0;
    CHECK(!CALL(object, 5, (void *, double, int, float, double *), 2.5, 4, 0.25f, &y) && y == 10.25);
    CHECK(CALL(object, 6, (void *, int *), &sum) == 0x80004005u && sum == 5);
    Variant v = {.type = 8, .text = SysAllocString(L"hello")}, copy = {0};
    u16 *text = SysAllocString(L"abc");
    CHECK(!((u32(STD *)(void *, Variant, u16 **, Variant *))object->vt[7])(object, v, &text, &copy));
    CHECK(SysStringLen(text) == 18 && copy.type == 8 && SysStringLen(copy.text) == 6);
    VariantClear(&v), VariantClear(&copy), SysFreeString(text);
    CHECK(!server.calls);
    server.refs = 1;

    CHECK(!QUERY(object, unknown, &identity) && !QUERY(identity, calc, &second) && second == object);
    // Interface pointers in both directions
    Object *hosted = 0, *given = 0;
    CHECK(!QUERY(object, host, &hosted) && !QUERY(object, dispatch_id, &given));
    check_dispatch(given); // the proxy of Windows itself
    check_dispatch(hosted); // that of an interface derived from it
    RELEASE(given);
    sum = 0;
    CHECK(!CALL(hosted, 7, (void *, void *, int *), &server, &sum) && sum == 23 && server.calls == 1); // called back
    CHECK(CALL(hosted, 7, (void *, void *, int *), 0, &sum) == 1);
    CHECK(!CALL(hosted, 7, (void *, void *, int *), object, &sum) && sum == 23 && server.calls == 1); // its own object
    CHECK(!CALL(hosted, 8, (void *, const void *, void **), calc, (void **)&given) && given == object);
    RELEASE(given);
    CHECK(!CALL(hosted, 8, (void *, const void *, void **), unknown, (void **)&given) && given == identity);
    RELEASE(given);
    CHECK(CALL(hosted, 8, (void *, const void *, void **), other_iid, (void **)&given) == 0x80004002u && !given);
    CHECK(!CALL(hosted, 9, (void *, void **), (void **)&given) && given == object);
    CHECK(!CALL(hosted, 9, (void *, void **), (void **)&given) && !given);
    // Security of the proxy
    u32 level = 0, imp = 0;
    CHECK(!CoSetProxyBlanket(hosted, ~0u, ~0u, 0, 6, 3, 0, 0x40));
    CHECK(!CoQueryProxyBlanket(hosted, 0, 0, 0, &level, &imp, 0, 0) && level == 6 && imp == 3);
    CHECK(CALL(hosted, 7, (void *, void *, int *), 0, &sum) == 2); // now the server may act for this client
    CHECK(CoSetProxyBlanket(hosted, 10, 0, 0, 9, 3, 0, 0) == 0x80070057u);
    CHECK(CoSetProxyBlanket(&server, 10, 0, 0, 6, 3, 0, 0) == 0x80004002u && CoImpersonateClient() == 0x80010117u);
    RELEASE(hosted);
    CHECK(QUERY(object, other_iid, &second) == 0x80004002u && !second);
    RELEASE(object), RELEASE(identity);
    // 32-bit programs reach a 32-bit server with a message loop in two ways,
    // which do not share the identity of an object yet.
    CHECK(!CALL(factory, 3, (void *, void *, const void *, void **), 0, unknown, (void **)&second));
    CHECK(second == identity || (sizeof(H) == 4 && sta && !other));
    RELEASE(second);
    CHECK(WaitForSingleObject(done, 200) == 258); // still referenced
    // The lock belongs to the client, not to one reference of the factory.
    RELEASE(factory);
    CHECK(!RELEASE(object) && WaitForSingleObject(done, 3000) == 258);
    CHECK(!CoGetClassObject(served, 4, 0, class_factory, (void **)&factory) && !CALL(factory, 4, (void *, int), 0));
    RELEASE(factory);
    CHECK(!WaitForSingleObject(done, 10000));
    CoUninitialize();
    ExitProcess(0);
}
