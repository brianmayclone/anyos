// SPDX-License-Identifier: MIT
// The token of an administrator who has not agreed yet, included by token.c.
// Windows gives such a user two tokens. The one in use has Administrators for
// denials only, the linked one tells what the user is after agreeing. Setup
// programs look at both before they ask with the verb "runas". The linked token
// is for queries alone: no handle of it can start or act as anything, and the
// kernel knows nothing of it.
enum { ELEVATION_DEFAULT = 1, ELEVATION_LIMITED = 3, ELEVATION_FULL = 2 };

// Whether an account manages anyOS but is no administrator for Windows code,
// see administrator.h. The kernel answers for the own account, and for others
// only to an installer.
static int split_administrator(u32 principal) {
    const u32 uid = principal & 65535;
    if (administrator(uid)) return 0;
#ifdef _M_IX86
    return wxe_call(0x2ab, uid, 0x80000103u, 0, 0) == 1;
#else
    return WxeLocalUserName((char *)(uintptr_t)uid, 0x80000103u) == 1;
#endif
}
static u32 elevation_type(const Token *token) {
    return token->elevated ? ELEVATION_FULL : split_administrator(token->principal) ? ELEVATION_LIMITED : ELEVATION_DEFAULT;
}
static int linked_token(const Token *token, uintptr_t *out) {
    if (!allocate(token->principal, 8, 2, 1, token->session, out)) return 0; // TOKEN_QUERY, to identify
    enter();
    Token *linked = &tokens[*out % MAX_TOKENS];
    if (linked->handle == *out) linked->elevated = 1;
    leave();
    return 1;
}
