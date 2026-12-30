// SPDX-License-Identifier: MIT
// Check the Win64 classic theme policy by ordinal and by export name.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
typedef struct { int attribute; void *data; uintptr_t size; } Composition;
#define API __declspec(dllimport)
#define CHECK(code, cond) do { if (!(cond)) ExitProcess(code); } while (0)
API __declspec(noreturn) void ExitProcess(U);
API H LoadLibraryW(const W *);
API U GetLastError(void);
API void *GetProcAddress(H, const char *);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API int DestroyWindow(H);

static void *resolve(H dll, H ordinal, const char *name) {
    void *entry = GetProcAddress(dll, (const char *)ordinal);
    CHECK((U)ordinal, entry && entry == GetProcAddress(dll, name));
    return entry;
}

void mainCRTStartup(void) {
    H theme = LoadLibraryW(L"uxtheme.dll"), user = LoadLibraryW(L"user32.dll");
    CHECK(1, theme && user);
    H (*open_nc)(H, const W *) = resolve(theme, 49, "OpenNcThemeData");
    void (*refresh)(void) = resolve(theme, 104, "RefreshImmersiveColorPolicyState");
    int (*contrast)(int) = resolve(theme, 106, "GetIsImmersiveColorUsingHighContrast");
    int (*apps_dark)(void) = resolve(theme, 132, "ShouldAppsUseDarkMode");
    int (*allow)(H, int) = resolve(theme, 133, "AllowDarkModeForWindow");
    int (*prefer)(int) = resolve(theme, 135, "SetPreferredAppMode");
    int (*allowed)(H) = resolve(theme, 137, "IsDarkModeAllowedForWindow");
    int (*system_dark)(void) = resolve(theme, 138, "ShouldSystemUseDarkMode");
    int (*app_allowed)(void) = resolve(theme, 139, "IsDarkModeAllowedForApp");
    CHECK(2, !GetProcAddress(theme, (const char *)105));
    int (*compose)(H, const Composition *) = GetProcAddress(user, "SetWindowCompositionAttribute");
    CHECK(3, compose);

    H window = CreateWindowExW(0, L"STATIC", L"Theme policy", 0x80c80000, 20, 20, 240, 100, 0, 0, 0, 0);
    CHECK(4, window && !open_nc(window, L"ScrollBar"));
    refresh();
    CHECK(5, !contrast(0) && !contrast(1));
    enum { DEFAULT = 0, DARK = 2, LIGHT = 3 };
    CHECK(6, prefer(LIGHT) == DEFAULT && !apps_dark() && !app_allowed());
    CHECK(7, prefer(DARK) == LIGHT && apps_dark() && app_allowed());
    CHECK(8, !system_dark() && !allowed(window));
    CHECK(9, allow(window, 1) && allowed(window));
    CHECK(10, allow(window, 0) && !allowed(window) && apps_dark());
    CHECK(11, !allow(0, 1) && !allowed(0));

    int enabled = 1;
    Composition option = {0x7fffffff, &enabled, sizeof enabled};
    CHECK(12, !compose(window, &option));
    option.attribute = 26; // WCA_USEDARKMODECOLORS
    CHECK(13, !compose(0, &option));
    CHECK(18, !compose(window, &option) && GetLastError() == 50);
    CHECK(14, allow(window, 1) && DestroyWindow(window));
    CHECK(15, !allowed(window) && !allow(window, 1) && !compose(window, &option));
    CHECK(16, prefer(LIGHT) == DARK && !apps_dark() && !app_allowed());
    CHECK(17, prefer(DEFAULT) == LIGHT);
    CHECK(19, prefer(1) == DEFAULT && app_allowed() && apps_dark() == system_dark());
    CHECK(20, prefer(DEFAULT) == 1);
    ExitProcess(0);
}
