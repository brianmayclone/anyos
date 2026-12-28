// SPDX-License-Identifier: MIT
// PE32+: CREDUI. anyOS has no window yet that asks for the account of a
// server. The functions say so, and never that the user has cancelled.
#include "calls64.h"
enum { UNSUPPORTED = 50, BAD_ARG = 87, NOT_FOUND = 1168 };

EXPORT u32 CredUIPromptForWindowsCredentialsW(const void *info, u32 error, u32 *package, const void *in, u32 in_bytes,
                                              void **out, u32 *out_bytes, int *save, u32 flags) {
    (void)info, (void)error, (void)in, (void)in_bytes, (void)save, (void)flags;
    if (!package || !out || !out_bytes) return BAD_ARG;
    *out = NULL, *out_bytes = 0;
    return UNSUPPORTED;
}
EXPORT u32 CredUIPromptForCredentialsW(const void *info, const u16 *target, void *context, u32 error, u16 *user, u32 user_room,
                                       u16 *password, u32 password_room, int *save, u32 flags) {
    (void)info, (void)target, (void)context, (void)error, (void)save, (void)flags;
    return user && user_room && password && password_room ? UNSUPPORTED : BAD_ARG;
}
EXPORT u32 SspiPromptForCredentialsW(const u16 *target, void *info, u32 error, const u16 *package, void *in, void **out,
                                     int *save, u32 flags) {
    (void)target, (void)info, (void)error, (void)package, (void)in, (void)save, (void)flags;
    if (!out) return BAD_ARG;
    *out = NULL;
    return UNSUPPORTED;
}
// Nothing waits for a confirmation, because nothing was asked.
EXPORT u32 CredUIConfirmCredentialsW(const u16 *target, int confirm) { return (void)confirm, target ? NOT_FOUND : BAD_ARG; }
EXPORT int CredPackAuthenticationBufferW(u32 flags, const u16 *user, const u16 *password, u8 *out, u32 *bytes) {
    (void)flags, (void)out;
    return fail_with(user && password && bytes ? UNSUPPORTED : BAD_ARG);
}
EXPORT int CredUnPackAuthenticationBufferW(u32 flags, const void *in, u32 in_bytes, u16 *user, u32 *user_room, u16 *domain,
                                           u32 *domain_room, u16 *password, u32 *password_room) {
    (void)flags, (void)in, (void)in_bytes, (void)user, (void)user_room, (void)domain, (void)domain_room, (void)password,
        (void)password_room;
    return fail_with(in && in_bytes ? UNSUPPORTED : BAD_ARG);
}
