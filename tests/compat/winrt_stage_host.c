// SPDX-License-Identifier: MIT
// Host adapter for the PackageManager extension table. The test supplies
// the base object's reference count and the strings used by the URI factory.
// msix_host supplies the sandbox and the signature stand-in.
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include "package_manager.h"
#include <string.h>

static u32 refs = 1;
static u32 retain(void *p) { assert(p); return ++refs; }
static u32 release(void *p) { assert(p); return --refs; }

enum { POINTER = 0x80004003, BAD_ARG = 0x80070057, NOT_IMPL = 0x80004001, NOMEM = 0x8007000e };
enum { URI, STAGE_OPTIONS };
typedef struct {
    void *const *table;
    u32 refs, kind;
    void *snapshot, *item;
} Object;
// Only construction and the scalar preferences are needed on the host.
static void *const *methods(u32 kind) {
    static void *const tables[2] = {NULL, NULL};
    assert(kind <= STAGE_OPTIONS);
    return &tables[kind];
}
static u16 wxe_uppercase(u16 c) { return c >= 'a' && c <= 'z' ? c - 32 : c; }
static const u16 *WindowsGetStringRawBuffer(const u16 *s, u32 *n) {
    *n = 0;
    while (s[*n]) ++*n;
    return s;
}
static u32 WindowsCreateString(const u16 *s, u32 n, void **out) {
    *out = malloc((n + 1) * sizeof *s);
    if (!*out) return NOMEM;
    ((u16 *)*out)[n] = 0;
    memcpy(*out, s, n * sizeof *s);
    return 0;
}
#include "file_uri.h"
#include "stage_options.h"
#include "msix_deploy.h"
#include "shlwapi_urls.h"

// Model the verification step separately from the actual WinRT result.
// Restrict host file access to a single file at the root of the fixture drive.
static u32 describe_source(FileUri *uri) {
    static const u16 prefix[] = L"file:///C:/";
    const u32 start = sizeof prefix / sizeof *prefix - 1;
    if (uri->length <= start || uri->length >= 260) return NOT_IMPL;
    void *absolute;
    u32 hr = uri_absolute(uri, &absolute);
    if (hr) return hr;
    const u16 *url = absolute;
    u16 path[260];
    u32 units = 260;
    if (memcmp(url, prefix, start * sizeof *url)) hr = NOT_IMPL;
    else if (url[start] == '.') hr = BAD_ARG;
    for (u32 i = start; !hr && i < uri->length; ++i) {
        if (url[i] == '/' || url[i] == '\\' || (url[i] == '%' &&
            (i + 2 >= uri->length || url[i+1] != '2' || url[i+2] != '0'))) hr = BAD_ARG;
    }
    if (!hr) hr = PathCreateFromUrlW(url, path, &units, 0);
    free(absolute);
    if (hr) return hr;
    MsixSummary summary;
    // No installation or registration. The write pass would additionally
    // have to verify the individual blocks of non-manifest files.
    return msix_describe(path, &summary);
}


u32 probe_stage(u16 *path) {
    void *uri, *options, *manager9;
    assert(!create_uri(NULL, path, &uri));
    assert(!create_stage(NULL, &options));
    u8 force = 0;
    assert(!stage_set_force(options, 1) && !stage_force(options, &force) && force);

    // IPackageManager9, slots 6/7/8: FindProvisionedPackages, Add, Stage.
    static const u32 iid[] = {0x1aa79035, 0x4b2ecc71, 0x04c7a680, 0xa779851d};
    static void *const base[] = {NULL, retain, release};
    void *const *manager = base;
    assert(!package_manager_part(&manager, iid, &manager9) && manager9 && refs == 2);
    void *const *table = *(void *const **)manager9;
    typedef u32 (*Stage)(void *, void *, void *, void **);
    Stage stage = (Stage)table[8];
    void *operation = &manager;
    assert(stage(manager9, uri, options, NULL) == POINTER);
    u32 hr = stage(manager9, uri, options, &operation);
    assert(hr == NOT_IMPL && !operation);
    printf("%08x ", hr);
    u32 description = describe_source(uri);
    assert(!((u32 (*)(void *))table[2])(manager9) && refs == 1);
    free(options);
    free(uri);
    return description;
}
