// SPDX-License-Identifier: MIT
// Resolve Win64 delay imports through the shipped API sets. A reference
// header is caller-owned, including the two opaque words before its pointer.
#pragma once
IMPORT uintptr_t LoadLibraryA(const char *);
IMPORT void *GetProcAddress(uintptr_t, const char *);

typedef struct {
    void *factory;
    unsigned (*initialize)(unsigned);
    void (*uninitialize)(void);
} AgileProbe;

static unsigned call_from_sta(void *context) {
    AgileProbe *probe = context;
    typedef unsigned (*Create)(void *, unsigned, void **);
    typedef unsigned (*Read)(void *, unsigned *);
    typedef unsigned (*Release)(void *);
    if (probe->initialize(0)) return 1;
    void *box;
    unsigned value = 0;
    int failed = (*(Create **)probe->factory)[11](probe->factory, 73, &box) ||
                 (*(Read **)box)[12](box, &value) || value != 73 ||
                 (*(Release **)box)[2](box);
    probe->uninitialize();
    return failed;
}

typedef struct {
    void *const *vtable;
    unsigned refs, calls;
    void *sender;
} ViewHandler;
static unsigned view_addref(ViewHandler *h) { return ++h->refs; }
static unsigned view_release(ViewHandler *h) { return --h->refs; }
static unsigned view_invoke(ViewHandler *h, void *sender, void *args) {
    if (args || sender != h->sender) return 0x80070057;
    h->calls++;
    return 0;
}
static int test_view_notifications(void *settings, void *scaling, TestKey key, const uint16_t *name) {
    static void *const methods[] = {NULL, view_addref, view_release, view_invoke};
    ViewHandler handler = {methods, 1, 0, settings};
    typedef unsigned (*Subscribe)(void *, void *, int64_t *);
    typedef unsigned (*Unsubscribe)(void *, int64_t);
    int (*peek)(void *, uintptr_t, unsigned, unsigned, unsigned) =
        GetProcAddress(LoadLibraryA("user32.dll"), "PeekMessageW");
    void (*delay)(unsigned) = GetProcAddress(LoadLibraryA("kernel32.dll"), "Sleep");
    int64_t token = 0;
    uintptr_t msg[8];
    unsigned percent = 125;
    if (!peek || !delay || (*(Subscribe **)scaling)[7](scaling, &handler, &token) ||
        !token || handler.refs != 2)
        return 0;
    int ok = !RegSetValueExW(key, name, 0, 4, &percent, 4);
    delay(275);
    peek(msg, 0, 0xffff, 0xffff, 0);
    peek(msg, 0, 0xffff, 0xffff, 0);
    if ((*(Unsubscribe **)scaling)[8](scaling, token)) return 0;
    return ok && handler.refs == 1 && handler.calls == 1;
}

static unsigned network_changed(ViewHandler *handler, void *sender) {
    (void)sender;
    handler->calls++;
    return 0;
}

static __declspec(noinline) int test_winrt(void) {
    typedef struct {
        unsigned flags, length, opaque[2];
        const Unit *buffer;
    } Header;
    _Static_assert(sizeof(Header) == 24 && offsetof(Header, buffer) == 16, "Win64 HSTRING_HEADER");
    uintptr_t base = LoadLibraryA("api-ms-win-core-winrt-l1-1-0.dll");
    uintptr_t strings = LoadLibraryA("api-ms-win-core-winrt-string-l1-1-0.dll");
    uintptr_t combase = LoadLibraryA("combase.dll");
    if (!base || !strings || !combase)
        return 236;
#define RESOLVE(lib, type, name, args) \
    type (*name) args = GetProcAddress(lib, #name); \
    if (!name) return 237
    RESOLVE(strings, unsigned, WindowsCreateString, (const Unit *, unsigned, void **));
    RESOLVE(strings, unsigned, WindowsCreateStringReference, (const Unit *, unsigned, Header *, void **));
    RESOLVE(strings, unsigned, WindowsDuplicateString, (void *, void **));
    RESOLVE(strings, unsigned, WindowsDeleteString, (void *));
    RESOLVE(strings, unsigned, WindowsConcatString, (void *, void *, void **));
    RESOLVE(strings, unsigned, WindowsCompareStringOrdinal, (void *, void *, int *));
    RESOLVE(strings, unsigned, WindowsGetStringLen, (void *));
    RESOLVE(strings, const Unit *, WindowsGetStringRawBuffer, (void *, unsigned *));
    RESOLVE(combase, unsigned, WindowsStringHasEmbeddedNull, (void *, int *));
    RESOLVE(combase, int, WindowsIsStringEmpty, (void *));
    RESOLVE(base, unsigned, RoInitialize, (unsigned));
    RESOLVE(base, void, RoUninitialize, (void));
    RESOLVE(base, unsigned, RoActivateInstance, (void *, void **));
    RESOLVE(base, unsigned, RoGetActivationFactory, (void *, const void *, void **));
    uintptr_t errors = LoadLibraryA("api-ms-win-core-winrt-error-l1-1-0.dll");
    if (!errors) return 3410;
    RESOLVE(errors, int, RoOriginateErrorW, (unsigned, unsigned, const Unit *));
    RESOLVE(errors, int, RoOriginateError, (unsigned, Header *));
    RESOLVE(errors, int, RoTransformError, (unsigned, unsigned, Header *));
    RESOLVE(errors, unsigned, GetRestrictedErrorInfo, (void **));
    RESOLVE(combase, unsigned, SetRestrictedErrorInfo, (void *));
    RESOLVE(LoadLibraryA("oleaut32.dll"), void, SysFreeString, (Unit *));
    if (!GetProcAddress(errors, "RoFailFastWithErrorContext")) return 3411;
#undef RESOLVE

    {
        unsigned (*reserve)(unsigned, Unit **, void **) =
            GetProcAddress(strings, "WindowsPreallocateStringBuffer");
        unsigned (*promote)(void *, void **) = GetProcAddress(strings, "WindowsPromoteStringBuffer");
        unsigned (*discard)(void *) = GetProcAddress(combase, "WindowsDeleteStringBuffer");
        if (!reserve || !promote || !discard) return 3440;
        Unit *p;
        void *buffer, *result, *copy;
        if (reserve(3, &p, &buffer) || !p || !buffer || p[3]) return 3441;
        p[0] = 'a'; p[1] = 0; p[2] = 'z'; p[3] = '!';
        if (promote(buffer, &result) != 0x80070057 || result) return 3442;
        p[3] = 0;
        if (promote(buffer, &result) || !result || WindowsGetStringLen(result) != 3 ||
            WindowsGetStringRawBuffer(result, NULL) != p || p[1] || p[2] != 'z' ||
            WindowsDuplicateString(result, &copy) || WindowsDeleteString(result) ||
            WindowsGetStringRawBuffer(copy, NULL)[0] != 'a' || WindowsDeleteString(copy) ||
            reserve(2, &p, &buffer) || discard(buffer) || reserve(0, &p, &buffer) || buffer ||
            promote(buffer, &result) || result || reserve(1, NULL, &buffer) != 0x80004003 ||
            promote(NULL, NULL) != 0x80004003) return 3443;
    }
    Unit text[4] = {'x', 0, 'y', 0};
    Header header;
    void *ref = &header, *owned, *copy, *full;
    unsigned n = 7;
    int embedded, order;
    if (WindowsCreateString(NULL, 0, &ref) || ref || !WindowsIsStringEmpty(NULL) ||
        *WindowsGetStringRawBuffer(NULL, &n) || n ||
        WindowsCreateStringReference(text, 2, &header, &ref) != 0x80070057 ||
        WindowsCreateStringReference(text, 3, &header, &ref) || ref != &header ||
        header.flags != 1 || header.length != 3 || header.buffer != text ||
        WindowsStringHasEmbeddedNull(ref, &embedded) || !embedded ||
        WindowsDuplicateString(ref, &owned) || owned == ref || WindowsDeleteString(ref))
        return 238;
    text[0] = 'z';
    if (WindowsDuplicateString(owned, &copy) || copy != owned || WindowsDeleteString(owned) ||
        WindowsGetStringLen(copy) != 3 || WindowsConcatString(copy, copy, &full) ||
        WindowsCompareStringOrdinal(full, copy, &order) || order != 1 || WindowsDeleteString(copy))
        return 239;
    const Unit *buf = WindowsGetStringRawBuffer(full, &n);
    if (n != 6 || buf[0] != 'x' || buf[1] || buf[2] != 'y' || buf[3] != 'x' ||
        buf[4] || buf[5] != 'y' || buf[6] || WindowsDeleteString(full))
        return 240;

    Header id = {1, 44, {17, 23}, L"Windows.Management.Deployment.PackageManager"};
    static const uint8_t iid[16] = {0x35, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46};
    void *factory, *manager;
    if (RoActivateInstance(&id, &manager) != 0x800401f0 || manager || RoInitialize(1) ||
        RoInitialize(0) != 0x80010106 || RoGetActivationFactory(&id, iid, &factory) || !factory ||
        RoActivateInstance(&id, &manager) || !manager || WindowsDeleteString(&id) ||
        id.opaque[0] != 17 || id.opaque[1] != 23)
        return 241;
    typedef unsigned (*Release)(void *);
    if ((*(Release **)factory)[2](factory) || (*(Release **)manager)[2](manager))
        return 242;
    {
        typedef unsigned (*Details)(void *, Unit **, unsigned *, Unit **, Unit **);
        typedef unsigned (*QueryError)(void *, const void *, void **);
        static const unsigned normal[] = {0x1cf2b120, 0x101b547d, 0x0008658e, 0x19d12b2b};
        void *info, *other;
        Unit *desc, *message, *sid;
        unsigned code;
        Header converted = {1, 4, {0, 0}, L"info"};
        if (RoOriginateErrorW(0, 4, L"test") ||
            !RoOriginateErrorW(0x80004005, 2, L"test") ||
            GetRestrictedErrorInfo(&info) || !info ||
            GetRestrictedErrorInfo(&other) != 1 || other ||
            (*(QueryError **)info)[0](info, normal, &other) ||
            (*(Release **)other)[2](other) != 1 ||
            (*(Details **)info)[3](info, &desc, &code, &message, &sid) ||
            code != 0x80004005 || !message || message[0] != 't' || message[1] != 'e' ||
            message[2] || SetRestrictedErrorInfo(info) || (*(Release **)info)[2](info) != 1)
            return 3412;
        SysFreeString(desc); SysFreeString(message); SysFreeString(sid);
        if (RoTransformError(0x80004005, 0x80004005, &converted) ||
            !RoTransformError(0x80004005, 0x80070057, &converted) ||
            GetRestrictedErrorInfo(&info) || !info ||
            (*(Details **)info)[3](info, &desc, &code, &message, &sid) ||
            code != 0x80070057 || !message || message[0] != 'i' || message[3] != 'o' ||
            message[4] || (*(Release **)info)[2](info) ||
            !RoOriginateError(0x80070057, &converted) || SetRestrictedErrorInfo(NULL) ||
            GetRestrictedErrorInfo(&info) != 1 || info) return 3413;
        SysFreeString(desc); SysFreeString(message); SysFreeString(sid);
    }
    {
        static const unsigned core_id[] = {0x0aacf7a4, 0x49df5e1d, 0x6afb3480, 0xd15ebc68};
        static const unsigned map_id[] = {0x1b0d3570, 0x5ec20877, 0x953b2c8a, 0xca6a5039};
        Header core = {1, 45, {0, 0}, L"Windows.ApplicationModel.Core.CoreApplication"};
        Header key = {1, 5, {0, 0}, L"probe"};
        typedef unsigned (*Prop)(void *, void **);
        typedef unsigned (*Find)(void *, const void *, void **);
        typedef unsigned (*Insert)(void *, void *, void *, unsigned char *);
        typedef unsigned (*Remove)(void *, void *);
        typedef unsigned (*Count)(void *, unsigned *);
        void *first, *second, *map, *other, *found;
        unsigned char replaced;
        unsigned count;
        if (RoGetActivationFactory(&core, core_id, &first)) return 3450;
        if ((*(Prop **)first)[11](first, &map) ||
            (*(Find **)map)[0](map, map_id, &other) || (*(Release **)other)[2](other) != 1 ||
            (*(Insert **)map)[10](map, &key, first, &replaced) || replaced ||
            (*(Release **)map)[2](map) || (*(Release **)first)[2](first) != 1 ||
            RoGetActivationFactory(&core, core_id, &second) ||
            (*(Prop **)second)[11](second, &map) ||
            (*(Find **)map)[6](map, &key, &found) || found != first ||
            (*(Release **)found)[2](found) != 1 || (*(Count **)map)[7](map, &count) || count != 1 ||
            (*(Insert **)map)[10](map, &key, second, &replaced) || !replaced ||
            (*(Remove **)map)[11](map, &key) || (*(Count **)map)[7](map, &count) || count ||
            (*(Find **)map)[6](map, &key, &found) != 0x8000000b || found ||
            (*(Release **)map)[2](map) || (*(Release **)second)[2](second)) return 3451;
    }
    {
        static const unsigned meta_id[] = {0x997439fe,0x4a11f681,0x3ac116b4,0x36bae847};
#define RT_NAME(x) {1, sizeof(L##x)/2 - 1, {0, 0}, L##x}
        Header meta = RT_NAME("Windows.Foundation.Metadata.ApiInformation");
        Header comp = RT_NAME("Windows.UI.Composition.Compositor");
        Header method = RT_NAME("CreateSpriteVisual");
        Header unknown = RT_NAME("Test.Unknown");
        Header core = RT_NAME("Windows.ApplicationModel.Core.CoreApplication");
        Header props = RT_NAME("Properties");
        Header contract = RT_NAME("Windows.Foundation.UniversalApiContract");
#undef RT_NAME
        typedef unsigned (*Type)(void *, Header *, unsigned char *);
        typedef unsigned (*Member)(void *, Header *, Header *, unsigned char *);
        typedef unsigned (*Arity)(void *, Header *, Header *, unsigned, unsigned char *);
        typedef unsigned (*Version)(void *, Header *, unsigned short, unsigned short, unsigned char *);
        unsigned char yes;
        if (RoGetActivationFactory(&meta,meta_id,&factory)) return 3460;
        if ((*(Type **)factory)[6](factory,&comp,&yes) || !yes ||
            (*(Type **)factory)[6](factory,&unknown,&yes) || yes ||
            (*(Member **)factory)[7](factory,&comp,&method,&yes) || !yes ||
            (*(Arity **)factory)[8](factory,&comp,&method,0,&yes) || !yes ||
            (*(Arity **)factory)[8](factory,&comp,&method,1,&yes) || yes ||
            (*(Member **)factory)[10](factory,&core,&props,&yes) || !yes ||
            (*(Member **)factory)[11](factory,&core,&props,&yes) || !yes ||
            (*(Member **)factory)[12](factory,&core,&props,&yes) || yes ||
            (*(Version **)factory)[15](factory,&unknown,1,0,&yes) || yes ||
            (*(Version **)factory)[15](factory,&contract,65535,0,&yes) || yes ||
            (*(Release **)factory)[2](factory)) return 3461;
    }
    {
#define URI_TEXT(x) {1, sizeof(L##x)/2 - 1, {0, 0}, L##x}
        static const unsigned uri_factory[] = {0x44a9796f,0x4fdf723e,0x3e0318a2,0x84c0b075};
        Header name = URI_TEXT("Windows.Foundation.Uri");
        Header web = URI_TEXT("HTTPS://Example.org:8443/docs/a b.html?key=one#two");
        Header bad = URI_TEXT("https://example.org:65536/");
        Header empty = URI_TEXT("https:///page");
        Header asset = URI_TEXT("ms-appx:///assets/My Icon.png?size=16#light");
        Header ported = URI_TEXT("ms-appx://Sample.App:80/file");
        Header external = URI_TEXT("ms-appx-web://Sample.App/index.html");
#undef URI_TEXT
        typedef unsigned (*Create)(void *,Header *,void **);
        typedef unsigned (*Field)(void *,void **);
        typedef unsigned (*Port)(void *,int *);
        void *uri, *string;
        int port;
        if (RoGetActivationFactory(&name,uri_factory,&factory) ||
            (*(Create **)factory)[6](factory,&bad,&uri) != 0x80070057 || uri ||
            (*(Create **)factory)[6](factory,&empty,&uri) != 0x80070057 || uri ||
            (*(Create **)factory)[6](factory,&web,&uri) || (*(Release **)factory)[2](factory) ||
            (*(Port **)uri)[19](uri,&port) || port != 8443) return 3480;
        static const struct { unsigned slot; const Unit *expected; } fields[] = {
            {6,L"https://example.org:8443/docs/a%20b.html?key=one#two"},
            {9,L".html"},{10,L"#two"},{11,L"example.org"},{13,L"/docs/a%20b.html"},
            {14,L"?key=one"},{16,L"HTTPS://Example.org:8443/docs/a b.html?key=one#two"},{17,L"https"}
        };
        for (unsigned i = 0; i < sizeof fields/sizeof *fields; ++i) {
            if ((*(Field **)uri)[fields[i].slot](uri,&string)) return 3481;
            const Unit *text = WindowsGetStringRawBuffer(string,&n);
            for (unsigned j = 0; j < n; ++j)
                if (!fields[i].expected[j] || text[j] != fields[i].expected[j]) return 3482;
            if (fields[i].expected[n] || WindowsDeleteString(string)) return 3483;
        }
        if ((*(Release **)uri)[2](uri)) return 3484;
        if (RoGetActivationFactory(&name,uri_factory,&factory) ||
            (*(Create **)factory)[6](factory,&ported,&uri) != 0x80070057 || uri ||
            (*(Create **)factory)[6](factory,&asset,&uri) ||
            (*(Port **)uri)[19](uri,&port) || port != -1) return 3490;
        static const struct { unsigned slot; const Unit *expected; } assets[] = {
            {6,L"ms-appx:///assets/My%20Icon.png?size=16#light"},
            {9,L".png"},{10,L"#light"},{11,L""},{13,L"/assets/My%20Icon.png"},
            {14,L"?size=16"},{17,L"ms-appx"}
        };
        for (unsigned i = 0; i < sizeof assets/sizeof *assets; ++i) {
            if ((*(Field **)uri)[assets[i].slot](uri,&string)) return 3491;
            const Unit *text = WindowsGetStringRawBuffer(string,&n);
            for (unsigned j = 0; j < n; ++j)
                if (!assets[i].expected[j] || text[j] != assets[i].expected[j]) return 3492;
            if (assets[i].expected[n] || WindowsDeleteString(string)) return 3493;
        }
        if ((*(Release **)uri)[2](uri) || (*(Create **)factory)[6](factory,&external,&uri) ||
            (*(Field **)uri)[11](uri,&string) || (*(Release **)factory)[2](factory)) return 3494;
        const Unit *host = WindowsGetStringRawBuffer(string,&n);
        if (n != 10 || host[0] != 's' || host[6] != '.' || host[7] != 'a' ||
            WindowsDeleteString(string) || (*(Release **)uri)[2](uri)) return 3495;
    }
    Header desktop = {1, 36, {0, 0}, L"Windows.System.Profile.AnalyticsInfo"};
    static const unsigned profile_id[] = {0x1d5ee066, 0x5ba9188d, 0xaeac8743, 0x05e3e7b0};
    typedef unsigned (*Property)(void *, void **);
    void *info, *family;
    if (RoGetActivationFactory(&desktop, profile_id, &factory) || !factory ||
        (*(Property **)factory)[6](factory, &info) || (*(Release **)factory)[2](factory) ||
        (*(Property **)info)[6](info, &family) || (*(Release **)info)[2](info) ||
        WindowsGetStringLen(family) != 15 || WindowsDeleteString(family)) return 244;
    {
        Header ui = {1, 36, {0, 0}, L"Windows.UI.ViewManagement.UISettings"};
        static const unsigned colors_id[] = {0x03021be4, 0x47815254, 0x68519481, 0x7b6dd0f7};
        static const unsigned unknown_id[] = {0, 0, 0xc0, 0x46000000};
        typedef unsigned (*ViewQuery)(void *, const void *, void **);
        typedef unsigned (*ColorValue)(void *, unsigned, unsigned *);
        unsigned (*color)(int) = GetProcAddress(LoadLibraryA("user32.dll"), "GetSysColor");
        void *settings, *colors, *owner;
        unsigned value;
        if (!color || RoGetActivationFactory(&ui, iid, &factory) ||
            (*(Property **)factory)[6](factory, &settings) || (*(Release **)factory)[2](factory) ||
            (*(ViewQuery **)settings)[0](settings, colors_id, &colors) ||
            (*(ViewQuery **)colors)[0](colors, unknown_id, &owner) || owner != settings)
            return 3280;
        if ((*(ColorValue **)colors)[6](colors, 5, NULL) != 0x80004003 ||
            (*(ColorValue **)colors)[6](colors, 10, &value) != 0x80070057 ||
            (*(ColorValue **)colors)[6](colors, 5, &value) || value != (color(13) << 8 | 255) ||
            (*(ColorValue **)colors)[6](colors, 1, &value) || value != (color(8) << 8 | 255) ||
            (*(ColorValue **)settings)[18](settings, 11, &value) || value != (color(5) << 8 | 255))
            return 3281;
        static const unsigned scaling_id[] = {0xbad82401, 0x44f92721, 0xb22b91bb, 0x2f44be28};
        static const uint16_t scale_name[] = L"TextScaleFactor";
        typedef unsigned (*TextScale)(void *, double *);
        void *scaling;
        double scale;
        if ((*(ViewQuery **)colors)[0](colors, scaling_id, &scaling) ||
            (*(TextScale **)scaling)[6](scaling, NULL) != 0x80004003 ||
            (*(TextScale **)scaling)[6](scaling, &scale) || scale < 1.0)
            return 3290;
        TestKey key;
        if (RegCreateKeyExW(0x80000001u, L"Software\\Microsoft\\Accessibility", 0, NULL,
                            0, 3, NULL, &key, NULL))
            return 3291;
        // Only exercise mutations on an otherwise unconfigured guest.
        unsigned bytes = 4;
        if (RegGetValueW(key, NULL, scale_name, 0xffff, NULL, &value, &bytes) == 2) {
            int ok = scale == 1.0 && test_view_notifications(settings, scaling, key, scale_name) &&
                     !(*(TextScale **)scaling)[6](scaling, &scale) && scale == 1.25;
            if (RegDeleteValueW(key, scale_name) || !ok ||
                (*(TextScale **)scaling)[6](scaling, &scale) || scale != 1.0)
                return 3292;
        }
        if (RegCloseKey(key) || (*(Release **)scaling)[2](scaling))
            return 3293;
        static const unsigned source_id[] = {0x38, 0, 0xc0, 0x46000000};
        void *source, *weak, *resolved;
        if ((*(ViewQuery **)colors)[0](colors, source_id, &source) ||
            (*(Property **)source)[3](source, &weak) || !weak || (*(Release **)source)[2](source) ||
            (*(ViewQuery **)weak)[3](weak, unknown_id, &resolved) || resolved != settings ||
            (*(Release **)resolved)[2](resolved) != 3)
            return 3300;
        if ((*(Release **)owner)[2](owner) != 2 || (*(Release **)settings)[2](settings) != 1 ||
            (*(Release **)colors)[2](colors) || RoActivateInstance(&ui, &settings) ||
            (*(Release **)settings)[2](settings))
            return 3282;
        if ((*(ViewQuery **)weak)[3](weak, colors_id, &resolved) || resolved ||
            (*(Release **)weak)[2](weak))
            return 3301;
    }
    {
        Header comp = {1, 33, {0, 0}, L"Windows.UI.Composition.Compositor"};
        static const unsigned comp_id[] = {0xb403ca50, 0x4e837f8c, 0x45cc5f98, 0xd8360006};
        static const unsigned brush_id[] = {0xab0d7608, 0x40e930c0, 0x0ab668b5, 0x46fbd16b};
        static const unsigned unknown[] = {0, 0, 0xc0, 0x46000000};
        typedef unsigned (*Query)(void *, const void *, void **);
        typedef unsigned (*Brush)(void *, unsigned, void **);
        typedef unsigned (*Color)(void *, unsigned *);
        typedef unsigned (*SetColor)(void *, unsigned);
        void *owner, *same, *brush, *base_brush;
        unsigned value;
        if (RoGetActivationFactory(&comp, iid, &factory) ||
            (*(Property **)factory)[6](factory, &owner) || (*(Release **)factory)[2](factory) ||
            (*(Query **)owner)[0](owner, comp_id, &same) || same != owner ||
            (*(Release **)same)[2](same) != 1) return 3400;
        static const unsigned comp2_id[] = {0x735081dc, 0x45da5e24, 0x2ce38fa3, 0xa0a949c3};
        void *comp2;
        if ((*(Query **)owner)[0](owner, comp2_id, &comp2) ||
            (*(Query **)comp2)[0](comp2, unknown, &same) || same != owner ||
            (*(Release **)same)[2](same) != 2) return 3470;
        if ((*(Release **)comp2)[2](comp2)) return 3471;
        if ((*(Brush **)owner)[8](owner, 0x44332211, &brush) || (*(Release **)owner)[2](owner) != 1 ||
            (*(Query **)brush)[0](brush, brush_id, &base_brush) ||
            (*(Query **)base_brush)[0](base_brush, unknown, &same) || same != brush ||
            (*(Release **)same)[2](same) != 2 || (*(Release **)base_brush)[2](base_brush) ||
            (*(Color **)brush)[6](brush, &value) || value != 0x44332211 ||
            (*(SetColor **)brush)[7](brush, 0x99aabbcc) ||
            (*(Color **)brush)[6](brush, &value) || value != 0x99aabbcc ||
            (*(Release **)brush)[2](brush)) return 3401;
        if (RoActivateInstance(&comp, &owner) || (*(Property **)owner)[7](owner, &brush) ||
            (*(Color **)brush)[6](brush, &value) || value ||
            (*(Release **)brush)[2](brush) || (*(Release **)owner)[2](owner)) return 3402;
    }
    {
        Header session = {1, 47, {0, 0}, L"Windows.System.RemoteDesktop.InteractiveSession"};
        static const unsigned session_id[] = {0x60884631, 0x4576dd3a, 0x02e88d9c, 0xcebd1876};
        typedef unsigned (*IsRemote)(void *, unsigned char *);
        unsigned char remote[] = {1, 42};
        if (RoGetActivationFactory(&session, session_id, &factory) ||
            (*(IsRemote **)factory)[6](factory, NULL) != 0x80004003 ||
            (*(IsRemote **)factory)[6](factory, remote) || remote[0] || remote[1] != 42 ||
            (*(Release **)factory)[2](factory)) return 3380;
    }
    {
        Header net = {1, 50, {0, 0}, L"Windows.Networking.Connectivity.NetworkInformation"};
        static const unsigned network_id[] = {0x5074f851, 0x4165950d, 0x5636159c, 0xea1e4819};
        static void *const events[] = {NULL, view_addref, view_release, network_changed};
        ViewHandler handler = {events, 1, 0, NULL};
        typedef unsigned (*Listen)(void *, void *, int64_t *);
        typedef unsigned (*Cancel)(void *, int64_t);
        typedef unsigned (*Level)(void *, unsigned *);
        typedef unsigned (*Flag)(void *, unsigned char *);
        void *profile, *name;
        int64_t token;
        if (RoGetActivationFactory(&net, network_id, &factory) ||
            (*(Property **)factory)[7](factory, NULL) != 0x80004003 ||
            (*(Property **)factory)[7](factory, &profile)) return 3330;
        if (profile) {
            unsigned level;
            if ((*(Property **)profile)[6](profile, &name) || !WindowsGetStringLen(name) ||
                WindowsDeleteString(name) || (*(Level **)profile)[7](profile, &level) || level > 3)
                return 3331;
            void *cost;
            unsigned kind = 9;
            unsigned char limits[] = {1, 1, 1, 42};
            if ((*(Property **)profile)[9](profile, NULL) != 0x80004003 ||
                (*(Property **)profile)[9](profile, &cost) || (*(Level **)cost)[6](cost, &kind) ||
                kind != (level ? 1u : 0u) || (*(Flag **)cost)[7](cost, limits) ||
                (*(Flag **)cost)[8](cost, limits + 1) || (*(Flag **)cost)[9](cost, limits + 2) ||
                limits[0] || limits[1] || limits[2] || limits[3] != 42 ||
                (*(Release **)cost)[2](cost)) return 3334;
            // IConnectionProfile2, which Qt 6 uses without asking whether it exists
            static const unsigned second_id[] = {0xe2045145, 0x400c4c9f, 0xc77e5091, 0x8a88e2d6};
            static const unsigned network_unknown[] = {0, 0, 0xc0, 0x46000000};
            typedef unsigned (*Query)(void *, const void *, void **);
            void *second, *back, *signal = &second;
            unsigned domain = 9;
            limits[0] = limits[1] = 1;
            if ((*(Query **)profile)[0](profile, second_id, &second) || second == profile ||
                (*(Flag **)second)[6](second, limits) || (*(Flag **)second)[7](second, limits + 1) || limits[0] ||
                limits[1] || (*(Property **)second)[11](second, &signal) || signal ||
                (*(Level **)second)[12](second, &domain) || domain ||
                (*(Query **)second)[0](second, network_unknown, &back) || back != profile ||
                (*(Release **)back)[2](back) != 2 || (*(Release **)second)[2](second) ||
                (*(Release **)profile)[2](profile)) return 3335;
        }
        if ((*(Listen **)factory)[12](factory, &handler, &token) || !token || handler.refs != 2)
            return 3332;
        (*(Release **)factory)[2](factory);
        if (RoGetActivationFactory(&net, network_id, &factory) ||
            (*(Cancel **)factory)[13](factory, token) || handler.refs != 1 || handler.calls)
            return 3333;
        (*(Release **)factory)[2](factory);
    }
    Header policy = {1, 55, {0, 0}, L"Windows.Security.EnterpriseData.ProtectionPolicyManager"};
    static const unsigned statics2[] = {0xb68f9a8c, 0x464939e0, 0x0a07e4b2, 0xb379a5b8};
    typedef unsigned (*Enabled)(void *, uint8_t *);
    typedef unsigned (*Check)(void *, void *, void *, unsigned *);
    uint8_t status[2] = {1, 42};
    unsigned result = 5;
    if (RoGetActivationFactory(&policy, statics2, &factory) || !factory ||
        (*(Enabled **)factory)[14](factory, NULL) != 0x80004003 ||
        (*(Enabled **)factory)[14](factory, status) || status[0] || status[1] != 42 ||
        (*(Check **)factory)[7](factory, NULL, NULL, &result) != 0x80004001 ||
        result != 5 || (*(Release **)factory)[2](factory))
        return 243;
    Header limited = {1, 46, {0, 0}, L"Windows.ApplicationModel.LimitedAccessFeatures"};
    static const unsigned limited_id[] = {0x8be612d4, 0x5fbf302b, 0x991a32a6, 0x25893ee4};
    typedef unsigned (*Request)(void *, void *, void *, void *, void **);
    typedef unsigned (*Status)(void *, unsigned *);
    void *feature, *response, *name, *date = &limited;
    result = 0;
    if (RoGetActivationFactory(&limited, limited_id, &factory) || !factory ||
        WindowsCreateString(L"WXE.Test", 8, &feature) ||
        (*(Request **)factory)[6](factory, NULL, NULL, NULL, &response) != 0x80070057 ||
        response || (*(Request **)factory)[6](factory, feature, NULL, NULL, &response) ||
        !response || WindowsDeleteString(feature) || (*(Release **)factory)[2](factory) ||
        (*(Property **)response)[6](response, &name) ||
        (*(Status **)response)[7](response, &result) || result != 3 ||
        (*(Property **)response)[8](response, &date) || date ||
        (*(Release **)response)[2](response) || WindowsGetStringLen(name) != 8 ||
        WindowsGetStringRawBuffer(name, NULL)[7] != 't' || WindowsDeleteString(name))
        return 246;
    static const Unit prefs_name[] = L"Windows.System.UserProfile.GlobalizationPreferences";
    Header prefs = {1, sizeof prefs_name / 2 - 1, {0, 0}, prefs_name};
    static const unsigned prefs_id[] = {0x01bf4326, 0x4e96ed37, 0x34c1e9b0, 0x58a11e0d};
    typedef unsigned (*ViewAt)(void *, unsigned, void **);
    typedef unsigned (*ViewMany)(void *, unsigned, unsigned, void **, unsigned *);
    typedef unsigned (*ViewIndex)(void *, void *, unsigned *, uint8_t *);
    static const Unit *expected_prefs[] = {L"GregorianCalendar", L"12HourClock", L"USD", L"en-US"};
    if (RoGetActivationFactory(&prefs, prefs_id, &factory) || !factory) return 3270;
    for (unsigned i = 0; i < 4; ++i) {
        void *view, *value, *copy = (void *)1;
        unsigned n = 0;
        uint8_t found = 0;
        if ((*(Property **)factory)[6 + i](factory, &view) || !view ||
            (*(Status **)view)[7](view, &n) || n != 1 ||
            (*(ViewAt **)view)[6](view, 1, &copy) != 0x8000000b || copy ||
            (*(ViewAt **)view)[6](view, 0, &value) || !value ||
            (*(ViewIndex **)view)[8](view, value, &n, &found) || !found || n ||
            (*(ViewMany **)view)[9](view, 0, 1, &copy, &n) || n != 1 ||
            (*(Release **)view)[2](view) || WindowsDeleteString(value)) return 3271 + i;
        const Unit *raw = WindowsGetStringRawBuffer(copy, &n);
        for (unsigned j = 0; j <= n; ++j)
            if (raw[j] != expected_prefs[i][j] || (!raw[j] && j != n)) return 3275 + i;
        if (WindowsDeleteString(copy)) return 3280;
    }
    if ((*(Status **)factory)[11](factory, &result) || result ||
        (*(Release **)factory)[2](factory)) return 3281;
    static const Unit property_name[] = L"Windows.Foundation.PropertyValue";
    Header property = {1, sizeof property_name / 2 - 1, {0, 0}, property_name};
    static const unsigned property_id[] = {0x629bdbc8, 0x4ff4d932, 0x968db996, 0x58e8c1c5};
    static const unsigned boxed_id[] = {0x4bd682dd, 0x40e97554, 0x65829b9a, 0x627ede4e};
    typedef unsigned (*CreateScalar)(void *, unsigned, void **);
    typedef unsigned (*CreateString)(void *, void *, void **);
    typedef unsigned (*IsNumeric)(void *, uint8_t *);
    typedef unsigned (*Query)(void *, const void *, void **);
    void *box, *as_property;
    uint8_t numeric = 0;
    if (RoGetActivationFactory(&property, property_id, &factory) || !factory ||
        (*(CreateScalar **)factory)[11](factory, 0x81234567, &box) ||
        (*(Query **)box)[0](box, boxed_id, &as_property) || as_property != box ||
        (*(Release **)as_property)[2](as_property) != 1 ||
        (*(Status **)box)[6](box, &result) || result != 5 ||
        (*(IsNumeric **)box)[7](box, &numeric) || numeric != 1 ||
        (*(Status **)box)[12](box, &result) || result != 0x81234567 ||
        (*(Property **)box)[19](box, &name) != 0x80028ca0)
        return 247;
    // IReference<UInt32> has a table of its own and the identity of the box; IReference<Int32> is not there.
    static const unsigned reference_id[] = {0x513ef3af, 0x5325e784, 0xc2971ea9, 0xf31c11b8},
                          other_id[] = {0x548cefbd, 0x5fa0bc8a, 0x7495f28d, 0xf48bfc40}, base_id[] = {0, 0, 0xc0, 0x46000000};
    void *reference, *identity;
    if ((*(Query **)box)[0](box, reference_id, &reference) || !reference || reference == box ||
        (*(Status **)reference)[6](reference, &result) || result != 0x81234567 ||
        (*(Query **)reference)[0](reference, base_id, &identity) || identity != box ||
        (*(Release **)identity)[2](identity) != 2 || (*(Release **)reference)[2](reference) != 1 ||
        !(*(Query **)box)[0](box, other_id, &reference) || (*(Release **)box)[2](box))
        return 246;
    static const unsigned agile_id[] = {0x94ea2b94, 0x49e0e9cc, 0x64eeffc0, 0x905b8fca};
    AgileProbe probe = {NULL, RoInitialize, RoUninitialize};
    if ((*(Query **)factory)[0](factory, agile_id, &probe.factory) || probe.factory != factory)
        return 249;
    unsigned tid, code;
    uintptr_t worker = CreateThread(NULL, 0, call_from_sta, &probe, 0, &tid);
    if (!worker || WaitForSingleObject(worker, 5000) || !GetExitCodeThread(worker, &code) ||
        code || !CloseHandle(worker) || (*(Release **)probe.factory)[2](probe.factory) != 1)
        return 250;
    if (WindowsCreateString(L"Test", 4, &feature) ||
        (*(CreateString **)factory)[18](factory, feature, &box) || WindowsDeleteString(feature) ||
        (*(Release **)factory)[2](factory) || (*(Status **)box)[6](box, &result) || result != 12 ||
        (*(Property **)box)[19](box, &name) || (*(Release **)box)[2](box) ||
        WindowsGetStringLen(name) != 4 || WindowsGetStringRawBuffer(name, NULL)[1] != 'e' ||
        WindowsDeleteString(name))
        return 248;
    RoUninitialize();
    return 0;
}
