// SPDX-License-Identifier: MIT
// Win64 immersive policy. Classic controls retain their palette. Applications
// can opt in to drawing their own dark content without enabling DWM.
int SystemParametersInfoW(u32, u32, u32 *, u32);
enum { APP_DEFAULT, APP_ALLOW_DARK, APP_FORCE_DARK, APP_FORCE_LIGHT };
static u32 preferred_mode, contrast_state;
static const u16 dark_window_key[] = L"UseImmersiveDarkModeColors";

uintptr_t WIN(OpenNcThemeData, 8) OpenNcThemeData(uintptr_t h, const u16 *classes) {
    return OpenThemeData(h, classes);
}
void WIN(RefreshImmersiveColorPolicyState, 0) RefreshImmersiveColorPolicyState(void) {
    u32 hc[4] = {sizeof hc};
    if (SystemParametersInfoW(0x42, sizeof hc, hc, 0))
        __atomic_store_n(&contrast_state, 2 | (hc[1] & 1), __ATOMIC_RELEASE);
}
int WIN(GetIsImmersiveColorUsingHighContrast, 4) GetIsImmersiveColorUsingHighContrast(int refresh) {
    if (refresh || !__atomic_load_n(&contrast_state, __ATOMIC_ACQUIRE))
        RefreshImmersiveColorPolicyState();
    return __atomic_load_n(&contrast_state, __ATOMIC_ACQUIRE) & 1;
}
u32 WIN(SetPreferredAppMode, 4) SetPreferredAppMode(u32 mode) {
    if (mode > APP_FORCE_LIGHT) {
        SetLastError(87);
        return __atomic_load_n(&preferred_mode, __ATOMIC_ACQUIRE);
    }
    return __atomic_exchange_n(&preferred_mode, mode, __ATOMIC_ACQ_REL);
}
int WIN(IsDarkModeAllowedForApp, 0) IsDarkModeAllowedForApp(void) {
    u32 mode = __atomic_load_n(&preferred_mode, __ATOMIC_ACQUIRE);
    return mode == APP_ALLOW_DARK || mode == APP_FORCE_DARK;
}
static u32 theme_luma(u32 color) {
    return 299 * (color & 255) + 587 * ((color >> 8) & 255) + 114 * ((color >> 16) & 255);
}
int WIN(ShouldSystemUseDarkMode, 0) ShouldSystemUseDarkMode(void) {
    // COLOR_WINDOW and COLOR_WINDOWTEXT are the fixed WXE client colors.
    u32 back = GetSysColor(5), text = GetSysColor(8);
    return theme_luma(back) < theme_luma(text);
}
int WIN(ShouldAppsUseDarkMode, 0) ShouldAppsUseDarkMode(void) {
    u32 mode = __atomic_load_n(&preferred_mode, __ATOMIC_ACQUIRE);
    return !GetIsImmersiveColorUsingHighContrast(0) &&
        (mode == APP_FORCE_DARK || (mode == APP_ALLOW_DARK && ShouldSystemUseDarkMode()));
}
int WIN(AllowDarkModeForWindow, 8) AllowDarkModeForWindow(uintptr_t h, unsigned char allow) {
    if (!IsWindow(h)) return fail(1400);
    if (allow) return SetPropW(h, dark_window_key, 1);
    RemovePropW(h, dark_window_key);
    return 1;
}
int WIN(IsDarkModeAllowedForWindow, 4) IsDarkModeAllowedForWindow(uintptr_t h) {
    return IsDarkModeAllowedForApp() && GetPropW(h, dark_window_key) != 0;
}
typedef struct { int attribute; const void *value; size_t size; } CompositionOption;
int WIN(SetWindowCompositionAttribute, 8)
SetWindowCompositionAttribute(uintptr_t h, const CompositionOption *option) {
    if (!IsWindow(h)) return fail(1400);
    if (!option || !option->value || option->attribute != 26 || option->size != sizeof(int))
        return fail(87);
    // WCA_USEDARKMODECOLORS requests a DWM caption, unavailable in WXE.
    return fail(50);
}
