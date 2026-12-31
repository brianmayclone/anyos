// SPDX-License-Identifier: MIT
// newdev.dll for both widths: the driver packages of setup programs. A setup
// never gets rights in the kernel here. Its INF is opened with Device Manager,
// which checks the signature of the package, shows it and asks the user. What
// they decide is not known when the call returns, so it reports that nothing
// was installed. A success would be a guess.
#ifdef _M_IX86
#include "runtime.h"
#define WxeOpenPage(what, file) wxe_call(0x320, (u32)(what), file, 0, 0)
typedef u32 Handle;
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
#else
#include "calls64.h"
DISPATCH_IMPORT u32 WxeOpenPage(const void *, uintptr_t file);
typedef uintptr_t Handle;
#endif
u32 __stdcall GetFileAttributesW(const u16 *);
u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);

enum { PATH = 260, FOLDER = 0x10, E_NOT_FOUND = 2, E_REFUSED = 5, E_PARAMETER = 87, E_NAME = 123, E_CANCELLED = 1223, E_FLAGS = 1004 };

static int no(u32 error) {
    SetLastError(error);
    return 0;
}
static int hand_over(const u16 *inf, int *restart) {
    u16 path[PATH];
    if (restart) *restart = 0;
    if (!inf || !*inf) return no(E_PARAMETER);
    u32 n = GetFullPathNameW(inf, PATH, path, NULL);
    if (!n || n >= PATH) return no(E_NAME);
    for (u32 i = 0; i < 4; ++i)
        if (n < 5 || (path[n - 4 + i] | (i ? 0x20 : 0)) != (u16)".inf"[i]) return no(E_PARAMETER);
    u32 kind = GetFileAttributesW(path);
    if (kind == UINT32_MAX || (kind & FOLDER)) return no(E_NOT_FOUND);
    return no(WxeOpenPage(path, 1) ? E_CANCELLED : E_REFUSED);
}
static const u16 *wide(const char *text, u16 *out) {
    return text && MultiByteToWideChar(0, 0, text, -1, out, PATH) ? out : NULL;
}

int WIN(DiInstallDriverW, 16) DiInstallDriverW(Handle owner, const u16 *inf, u32 flags, int *restart) {
    enum { FORCE = 2 };
    (void)owner;
    return flags & ~(u32)FORCE ? no(E_FLAGS) : hand_over(inf, restart);
}
int WIN(DiInstallDriverA, 16) DiInstallDriverA(Handle owner, const char *inf, u32 flags, int *restart) {
    u16 path[PATH];
    return DiInstallDriverW(owner, wide(inf, path), flags, restart);
}
// Device Manager looks for the device of this computer that fits the package.
int WIN(UpdateDriverForPlugAndPlayDevicesW, 20)
    UpdateDriverForPlugAndPlayDevicesW(Handle owner, const u16 *device, const u16 *inf, u32 flags, int *restart) {
    enum { FORCE = 1, READ_ONLY = 2, SILENT = 4 };
    (void)owner;
    if (flags & ~(u32)(FORCE | READ_ONLY | SILENT)) return no(E_FLAGS);
    return device && *device ? hand_over(inf, restart) : no(E_PARAMETER);
}
int WIN(UpdateDriverForPlugAndPlayDevicesA, 20)
    UpdateDriverForPlugAndPlayDevicesA(Handle owner, const char *device, const char *inf, u32 flags, int *restart) {
    static const u16 any[] = {'*', 0};
    u16 path[PATH];
    return UpdateDriverForPlugAndPlayDevicesW(owner, device && *device ? any : NULL, wide(inf, path), flags, restart);
}
