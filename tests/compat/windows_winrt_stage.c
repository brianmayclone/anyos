// SPDX-License-Identifier: MIT
// Exercise the guest COM ABI separately from the host MSIX verifier.
#include <stdint.h>

typedef uint32_t U;
typedef uint16_t W;
#define API(t) __declspec(dllimport) t __stdcall
API(void) ExitProcess(U);
API(U) GetFileAttributesW(const W *);
API(U) RoInitialize(U);
API(void) RoUninitialize(void);
API(U) RoGetActivationFactory(void *, const U *, void **);
API(U) RoActivateInstance(void *, void **);
API(U) WindowsCreateString(const W *, U, void **);
API(U) WindowsDeleteString(void *);

typedef U (__stdcall *Query)(void *, const U *, void **);
typedef U (__stdcall *Release)(void *);
typedef U (__stdcall *Activate)(void *, void **);
typedef U (__stdcall *CreateUri)(void *, void *, void **);
typedef U (__stdcall *SetFlag)(void *, uint8_t);
typedef U (__stdcall *GetFlag)(void *, uint8_t *);
typedef U (__stdcall *Stage)(void *, void *, void *, void **);
#define CALL(o, i, type) ((type)(*(void ***)(o))[i])
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define STRING(s, out) CHECK(!WindowsCreateString(s, sizeof(s) / sizeof(W) - 1, &(out)))

void start(void) {
    static const U uri_factory[] = {0x44a9796f, 0x4fdf723e, 0x3e0318a2, 0x84c0b075};
    static const U activation[] = {0x35, 0, 0xc0, 0x46000000};
    static const U manager9[] = {0x1aa79035, 0x4b2ecc71, 0x04c7a680, 0xa779851d};
    void *name, *factory, *url, *uri, *options, *manager, *part;
    CHECK(!(GetFileAttributesW(L"C:\\stage.msix") & 0x10));
    CHECK(!RoInitialize(1));
    STRING(L"Windows.Foundation.Uri", name);
    CHECK(!RoGetActivationFactory(name, uri_factory, &factory) && factory);
    CHECK(!WindowsDeleteString(name));
    STRING(L"file:///C:/stage.msix", url);
    CHECK(!CALL(factory, 6, CreateUri)(factory, url, &uri) && uri);
    CHECK(!WindowsDeleteString(url));
    CALL(factory, 2, Release)(factory);

    STRING(L"Windows.Management.Deployment.StagePackageOptions", name);
    CHECK(!RoActivateInstance(name, &options) && options);
    CHECK(!WindowsDeleteString(name));
    CHECK(!CALL(options, 19, SetFlag)(options, 1));
    STRING(L"Windows.Management.Deployment.PackageManager", name);
    CHECK(!RoGetActivationFactory(name, activation, &factory) && factory);
    CHECK(!WindowsDeleteString(name));
    CHECK(!CALL(factory, 6, Activate)(factory, &manager) && manager);
    CALL(factory, 2, Release)(factory);
    CHECK(!CALL(manager, 0, Query)(manager, manager9, &part) && part);
    CALL(manager, 2, Release)(manager);

    // IPackageManager9::StagePackageByUriAsync must not promise a deployment.
    Stage stage = CALL(part, 8, Stage);
    void *operation = part;
    CHECK(stage(part, uri, options, 0) == 0x80004003);
    CHECK(stage(part, uri, options, &operation) == 0x80004001 && !operation);
    uint8_t flag[2] = {0, 73};
    CHECK(!CALL(options, 18, GetFlag)(options, flag) && flag[0] == 1 && flag[1] == 73);
    CHECK(!CALL(part, 2, Release)(part));
    CHECK(!CALL(options, 2, Release)(options));
    CHECK(!CALL(uri, 2, Release)(uri));
    RoUninitialize();
    ExitProcess(0);
}
