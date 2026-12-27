// SPDX-License-Identifier: MIT
// anyOS draws its own controls and offers no Windows visual styles. These
// calls answer as Windows does while visual styles are switched off: there
// is no active theme, so programs draw the classic look themselves.
enum { THEME_NOT_FOUND = 0x80070490u, THEME_BAD_HANDLE = 0x80070006u, THEME_POINTER = 0x80004003u };
int WIN(IsThemeActive, 0) IsThemeActive(void) { return 0; }
int WIN(IsAppThemed, 0) IsAppThemed(void) { return 0; }
int WIN(IsCompositionActive, 0) IsCompositionActive(void) { return 0; }
uintptr_t WIN(OpenThemeData, 8) OpenThemeData(uintptr_t h, const u16 *classes) {
    (void)h;
    SetLastError(classes ? THEME_NOT_FOUND : 0x80070057);
    return 0;
}
uintptr_t WIN(OpenThemeDataEx, 12) OpenThemeDataEx(uintptr_t h, const u16 *classes, u32 flags) {
    (void)flags;
    return OpenThemeData(h, classes);
}
uintptr_t WIN(OpenThemeDataForDpi, 12) OpenThemeDataForDpi(uintptr_t h, const u16 *classes, u32 dpi) {
    (void)dpi;
    return OpenThemeData(h, classes);
}
uintptr_t WIN(GetWindowTheme, 4) GetWindowTheme(uintptr_t h) { return (void)h, 0; }
u32 WIN(CloseThemeData, 4) CloseThemeData(uintptr_t theme) { return (void)theme, THEME_BAD_HANDLE; }
u32 WIN(GetThemeAppProperties, 0) GetThemeAppProperties(void) { return 0; }
u32 WIN(GetCurrentThemeName, 24)
GetCurrentThemeName(u16 *file, int files, u16 *color, int colors, u16 *size, int sizes) {
    if (file && files > 0) *file = 0;
    if (color && colors > 0) *color = 0;
    if (size && sizes > 0) *size = 0;
    return THEME_NOT_FOUND;
}
int WIN(IsThemePartDefined, 12) IsThemePartDefined(uintptr_t theme, int part, int state) {
    return (void)theme, (void)part, (void)state, 0;
}
int WIN(IsThemeBackgroundPartiallyTransparent, 12)
IsThemeBackgroundPartiallyTransparent(uintptr_t theme, int part, int state) {
    return (void)theme, (void)part, (void)state, 0;
}
u32 WIN(DrawThemeBackground, 24)
DrawThemeBackground(uintptr_t theme, uintptr_t dc, int part, int state, const void *rect, const void *clip) {
    (void)theme, (void)dc, (void)part, (void)state, (void)clip;
    return rect ? THEME_BAD_HANDLE : THEME_POINTER;
}
u32 WIN(GetThemeColor, 20) GetThemeColor(uintptr_t theme, int part, int state, int property, u32 *color) {
    (void)theme, (void)part, (void)state, (void)property;
    return color ? THEME_BAD_HANDLE : THEME_POINTER;
}
u32 WIN(GetThemeTransitionDuration, 24)
GetThemeTransitionDuration(uintptr_t theme, int part, int from, int to, int property, u32 *duration) {
    (void)theme, (void)part, (void)from, (void)to, (void)property;
    if (!duration) return THEME_POINTER;
    *duration = 0;
    return THEME_BAD_HANDLE;
}
u32 WIN(GetThemePartSize, 28)
GetThemePartSize(uintptr_t theme, uintptr_t dc, int part, int state, const void *rect, int kind, void *size) {
    (void)theme, (void)dc, (void)part, (void)state, (void)rect, (void)kind;
    return size ? THEME_BAD_HANDLE : THEME_POINTER;
}
#ifdef _M_IX86
// PE32+ routes this name to a service without an implementation.
u32 WIN(SetWindowTheme, 12) SetWindowTheme(uintptr_t h, const u16 *application, const u16 *classes) {
    (void)application, (void)classes;
    return IsWindow(h) ? 0x80004001 : THEME_BAD_HANDLE;
}
#endif
