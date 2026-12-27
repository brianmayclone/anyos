// SPDX-License-Identifier: MIT
// MPR and SENSAPI: shares of other computers and whether there is a network.
// Shares are mounted in anyOS, not by Windows programs, so the network of
// Windows has no provider here. A program shows no network places then.
#include "control_kit.h"
int __stdcall InternetGetConnectedState(u32 *, u32);
enum { BAD_HANDLE = 6, BAD_ARGUMENT = 87, BAD_ADDRESS = 487, NO_NETWORK = 1222, NOT_CONNECTED = 2250 };

u32 WIN(WNetOpenEnumW, 20) WNetOpenEnumW(u32 scope, u32 type, u32 usage, const void *place, uintptr_t *out) {
    (void)scope, (void)type, (void)usage, (void)place;
    if (!out) return BAD_ADDRESS;
    *out = 0;
    return NO_NETWORK;
}
u32 WIN(WNetOpenEnumA, 20) WNetOpenEnumA(u32 scope, u32 type, u32 usage, const void *place, uintptr_t *out) {
    return WNetOpenEnumW(scope, type, usage, place, out);
}
u32 WIN(WNetEnumResourceW, 16) WNetEnumResourceW(uintptr_t list, u32 *count, void *out, u32 *size) {
    return (void)list, (void)count, (void)out, (void)size, BAD_HANDLE;
}
u32 WIN(WNetEnumResourceA, 16) WNetEnumResourceA(uintptr_t list, u32 *count, void *out, u32 *size) {
    return WNetEnumResourceW(list, count, out, size);
}
u32 WIN(WNetCloseEnum, 4) WNetCloseEnum(uintptr_t list) { return (void)list, BAD_HANDLE; }
u32 WIN(WNetGetResourceInformationW, 16) WNetGetResourceInformationW(const void *place, void *out, u32 *size, u16 **rest) {
    return (void)out, (void)rest, place && size ? NO_NETWORK : BAD_ARGUMENT;
}
u32 WIN(WNetGetResourceParentW, 12) WNetGetResourceParentW(const void *place, void *out, u32 *size) {
    return (void)out, place && size ? NO_NETWORK : BAD_ARGUMENT;
}
u32 WIN(WNetAddConnection2W, 16) WNetAddConnection2W(const void *place, const void *password, const void *user, u32 flags) {
    return (void)password, (void)user, (void)flags, place ? NO_NETWORK : BAD_ARGUMENT;
}
u32 WIN(WNetAddConnection2A, 16) WNetAddConnection2A(const void *place, const void *password, const void *user, u32 flags) {
    return WNetAddConnection2W(place, password, user, flags);
}
u32 WIN(WNetCancelConnection2W, 12) WNetCancelConnection2W(const void *name, u32 flags, int force) {
    return (void)flags, (void)force, name ? NOT_CONNECTED : BAD_ARGUMENT;
}
u32 WIN(WNetCancelConnection2A, 12) WNetCancelConnection2A(const void *name, u32 flags, int force) {
    return WNetCancelConnection2W(name, flags, force);
}

int WIN(IsNetworkAlive, 4) IsNetworkAlive(u32 *kind) {
    if (!kind) {
        SetLastError(BAD_ARGUMENT);
        return 0;
    }
    const int alive = InternetGetConnectedState(NULL, 0);
    *kind = alive ? 1 : 0; // NETWORK_ALIVE_LAN
    SetLastError(0); // the documented way to tell an answer from a failure
    return alive;
}
// Nothing is sent to the other computer. The answer is whether there is a
// network, and the speed stays unknown.
int WIN(IsDestinationReachableW, 8) IsDestinationReachableW(const u16 *name, u32 *info) {
    if (!name || !*name) {
        SetLastError(BAD_ARGUMENT);
        return 0;
    }
    if (info && info[0] >= 16) info[1] = 1, info[2] = info[3] = 0; // QOCINFO
    SetLastError(0);
    return InternetGetConnectedState(NULL, 0);
}
int WIN(IsDestinationReachableA, 8) IsDestinationReachableA(const char *name, u32 *info) {
    return IsDestinationReachableW(name && *name ? L"x" : NULL, info);
}
