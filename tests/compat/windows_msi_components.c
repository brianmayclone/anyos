// SPDX-License-Identifier: MIT
// The functions of msi.dll with which a program finds its own components, for
// a component, a product and a group that no package has installed. Programs
// load all of them by name and do without the installer if one is missing.
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
API void *LoadLibraryA(const char *);
API void *GetProcAddress(void *, const char *);
API __declspec(noreturn) void ExitProcess(U);
enum { INVALID = 87, UNKNOWN_PRODUCT = 1605 };
#define NONE "{6D1F0B52-9C1E-4A0B-8E57-3B6E0C2D9A71}"

void mainCRTStartup(void) {
    void *msi = LoadLibraryA("msi.dll");
    if (!msi) ExitProcess(1);
    U (*code_a)(const char *, char *) = (void *)GetProcAddress(msi, "MsiGetProductCodeA");
    U (*code_w)(const W *, W *) = (void *)GetProcAddress(msi, "MsiGetProductCodeW");
    U (*again_a)(const char *, const char *, U) = (void *)GetProcAddress(msi, "MsiReinstallFeatureA");
    U (*again_w)(const W *, const W *, U) = (void *)GetProcAddress(msi, "MsiReinstallFeatureW");
    U (*component)(const char *, const char *, const char *, U, char *, U *) =
        (void *)GetProcAddress(msi, "MsiProvideComponentA");
    U (*qualified)(const char *, const char *, U, char *, U *) =
        (void *)GetProcAddress(msi, "MsiProvideQualifiedComponentA");
    if (!code_a || !code_w || !again_a || !again_w || !component || !qualified) ExitProcess(2);
    if ((void *)code_a != GetProcAddress(msi, (const char *)65) ||
        (void *)again_a != GetProcAddress(msi, (const char *)126)) ExitProcess(3);

    char text[64] = "x";
    W wide[64] = {'x'};
    if (code_a(0, text) != INVALID || code_a(NONE, 0) != INVALID || code_a("no guid", text) != INVALID) ExitProcess(4);
    const U unknown = code_w((const W *)L"" NONE, wide);
    if (!unknown || code_a(NONE, text) != unknown || text[0] != 'x' || wide[0] != 'x') ExitProcess(5);
    if (again_a(0, "Feature", 2) != INVALID || again_a(NONE, 0, 2) != INVALID) ExitProcess(6);
    if (again_a(NONE, "Feature", 2) != UNKNOWN_PRODUCT) ExitProcess(7);
    if (again_w((const W *)L"" NONE, (const W *)L"Feature", 2) != UNKNOWN_PRODUCT) ExitProcess(8);
    U room = sizeof text;
    if (!component(NONE, "Feature", NONE, 0, text, &room)) ExitProcess(9);
    room = sizeof text;
    if (!qualified(NONE, "1033", 0, text, &room)) ExitProcess(10);
    ExitProcess(0);
}
