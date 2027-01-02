// SPDX-License-Identifier: MIT
// PE32+: libraries for parts of Windows that anyOS does not have. Programs
// load them on demand and end with an exception when one is missing. Each
// function answers what Windows documents for a system without that part.
#include "calls64.h"
enum { FALSE_RESULT = 1, INVALID_HANDLE = 6, UNSUPPORTED = 50, BAD_ARG = 87, TOO_LONG = 111, NOT_DONE = 0x80004001u,
       POINTER = 0x80004003u, WRONG_HANDLE = 0x80070006u, WRONG_ARG = 0x80070057u, NO_SERVER = 0x800706bau,
       NO_VIRTUAL_DISK = 0xc03a0015u };

// ---- WSCAPI: the Security Center does not run ----
EXPORT u32 WscGetSecurityProviderHealth(u32 providers, u32 *health) {
    (void)providers;
    if (!health) return WRONG_ARG;
    *health = 2; // WSC_SECURITY_PROVIDER_HEALTH_POOR goes with S_FALSE
    return FALSE_RESULT;
}
EXPORT u32 WscRegisterForChanges(void *reserved, Handle *out, void *callback, void *context) {
    (void)context;
    if (reserved || !out || !callback) return WRONG_ARG;
    *out = 0;
    return NO_SERVER;
}
EXPORT u32 WscUnRegisterChanges(Handle registration) { return (void)registration, WRONG_ARG; }

// ---- WLDP: no policy limits which scripts and programs may run ----
// PowerShell asks at its start and ends when wldp.dll lacks the function.
EXPORT u32 WldpGetLockdownPolicy(const void *host, u32 *state, u32 flags) {
    (void)host, (void)flags;
    if (!state) return WRONG_ARG;
    *state = 0; // WLDP_LOCKDOWN_UNDEFINED
    return 0;
}

// ---- NTDSAPI ----
// The name of a service on a server, as Kerberos and Negotiate take it. This
// needs no directory: it is "class/server".
EXPORT u32 DsClientMakeSpnForTargetServerW(const u16 *class, const u16 *server, u32 *length, u16 *out) {
    if (!class || !*class || !server || !*server || !length || (*length && !out)) return BAD_ARG;
    size_t a = 0, b = 0;
    while (class[a]) ++a;
    while (server[b]) ++b;
    size_t need = a + b + 2;
    if (need > UINT32_MAX) return BAD_ARG;
    u32 room = *length;
    *length = (u32)need;
    if (room < need) return TOO_LONG;
    __builtin_memcpy(out, class, a * sizeof *out);
    out[a] = '/';
    __builtin_memcpy(out + a + 1, server, (b + 1) * sizeof *out);
    return 0;
}

// ---- DAVCLNT: folders of web servers are not mounted by a redirector ----
EXPORT u32 DavRegisterAuthCallback(void *callback, u32 version) { return (void)callback, (void)version, 0; } // no handle
EXPORT void DavUnregisterAuthCallback(u32 handle) { (void)handle; }
EXPORT u32 DavInvalidateCache(const u16 *url) { return (void)url, BAD_ARG; } // not a file of the redirector
EXPORT u32 DavCancelConnectionsToServer(const u16 *name, int force) { return (void)name, (void)force, BAD_ARG; }
EXPORT u32 DavGetTheLockOwnerOfTheFile(const u16 *file, u16 *owner, u32 *bytes) {
    (void)file, (void)owner;
    if (!bytes) return BAD_ARG;
    *bytes = 0;
    return UNSUPPORTED;
}

// ---- SRPAPI: no enterprise manages this computer ----
EXPORT u32 SrpGetEnterpriseIds(Handle token, u32 *bytes, const u16 **ids, u32 *count) {
    (void)token, (void)ids;
    if (!bytes || !count) return WRONG_ARG;
    *bytes = 0, *count = 0;
    return 0;
}
EXPORT u32 SrpGetEnterprisePolicy(Handle token, u32 *policy) {
    (void)token;
    if (!policy) return WRONG_ARG;
    *policy = 0; // ENTERPRISE_POLICY_NONE
    return 0;
}
EXPORT u32 SrpEnablePermissiveModeFileEncryption(const u16 *enterprise, void **context) {
    (void)enterprise;
    if (context) *context = NULL;
    return NOT_DONE;
}
EXPORT u32 SrpDisablePermissiveModeFileEncryption(void) { return NOT_DONE; }

// ---- VIRTDISK: a drive of anyOS is no file on another drive ----
EXPORT u32 GetStorageDependencyInformation(Handle object, u32 flags, u32 size, void *info, u32 *used) {
    (void)flags;
    if (!info || size < 8) return BAD_ARG;
    if (!object || object == (Handle)-1) return INVALID_HANDLE;
    if (used) *used = 0;
    return NO_VIRTUAL_DISK;
}

// ---- NINPUT: touch arrives as mouse messages, so there are no gestures ----
EXPORT u32 CreateInteractionContext(Handle *out) { return out ? *out = 0, NOT_DONE : POINTER; }
#define NO_CONTEXT(name) EXPORT u32 name(Handle context) { return (void)context, WRONG_HANDLE; }
NO_CONTEXT(DestroyInteractionContext)
NO_CONTEXT(RegisterOutputCallbackInteractionContext)
NO_CONTEXT(SetInteractionConfigurationInteractionContext)
NO_CONTEXT(SetPropertyInteractionContext)
NO_CONTEXT(SetCrossSlideParametersInteractionContext)
NO_CONTEXT(ResetInteractionContext)
NO_CONTEXT(GetStateInteractionContext)
NO_CONTEXT(AddPointerInteractionContext)
NO_CONTEXT(RemovePointerInteractionContext)
NO_CONTEXT(ProcessPointerFramesInteractionContext)
NO_CONTEXT(ProcessInertiaInteractionContext)
NO_CONTEXT(StopInteractionContext)

// ---- MFSENSORGROUP: nobody watches who uses the camera ----
EXPORT u32 MFCreateSensorActivityMonitor(void *callback, void **out) {
    (void)callback;
    return out ? *out = NULL, NOT_DONE : POINTER;
}

// ---- MSCMS: the desktop has one colour space, and there are no profiles ----
EXPORT Handle OpenColorProfileW(const void *profile, u32 access, u32 share, u32 creation) {
    (void)access, (void)share, (void)creation;
    return fail_with(profile ? UNSUPPORTED : BAD_ARG);
}
EXPORT int CloseColorProfile(Handle profile) { return (void)profile, fail_with(INVALID_HANDLE); }
EXPORT Handle CreateColorTransformW(const void *space, Handle destination, Handle target, u32 flags) {
    (void)destination, (void)target, (void)flags;
    return fail_with(space ? UNSUPPORTED : BAD_ARG);
}
EXPORT int TranslateColors(Handle transform, const void *in, u32 count, u32 from, void *out, u32 to) {
    (void)transform, (void)in, (void)count, (void)from, (void)out, (void)to;
    return fail_with(INVALID_HANDLE);
}
EXPORT int GetStandardColorSpaceProfileW(const u16 *machine, u32 space, u16 *out, u32 *bytes) {
    (void)space, (void)out;
    return fail_with(machine ? UNSUPPORTED : bytes ? 2015 : BAD_ARG); // ERROR_PROFILE_NOT_FOUND
}
