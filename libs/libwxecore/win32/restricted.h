// SPDX-License-Identifier: MIT
// Restricted tokens. A token record only describes the limits. The
// kernel combines them with those of the calling process, so a changed
// record can never grant anything. Bits as in kernel/src/task/restriction.rs.
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
enum { LIMITS_PROCESS, LIMITS_THREAD, RUN_THREAD, RUN_AS_PROCESS, TIGHTEN_PROCESS, RUN_FIRST_THREAD,
       LIMITS_FIRST_THREAD = 8, RUN_AS_USER = 18 };
enum { ACTING_SHIFT = 20 }; // impersonation level
enum { ID_USER = 1, ID_GROUP = 2, ID_ADMINISTRATORS = 4, ID_AUTHENTICATED = 8, ID_EVERYONE = 16, ID_LOGON = 32,
       ID_INTERACTIVE = 64 };
static const uint64_t HAS_ONLY = 1 << 16, VALID = 1ull << 63;
int wxe_is_child(uintptr_t);
uintptr_t wxe_child_owner(uintptr_t, u32);

static u32 limits_level(uint64_t limits, u32 principal) {
    u32 level = limits >> 32 & 0xffff, own = administrator(principal) ? 0x3000 : 0x2000;
    return level < own ? level : own;
}
static uint64_t both(uint64_t a, uint64_t b) {
    uint64_t only = a & b & HAS_ONLY ? a & b & 0xff00 : (a & HAS_ONLY ? a : b) & 0xff00;
    uint64_t level = a >> 32 < b >> 32 ? a >> 32 : b >> 32;
    return ((a | b) & (0xff | HAS_ONLY)) | only | level << 32;
}

// The bit of a SID that this principal has, 0 for any other SID.
static u32 identity_of(const u8 *s, u32 principal, u32 session) {
    if (!s || s[0] != 1 || s[2] | s[3] | s[4] | s[5] | s[6]) return 0;
    const u32 *sub = (const u32 *)(s + 8);
    if (s[1] == 1 && s[7] == 1 && sub[0] == 0) return ID_EVERYONE;
    if (s[1] == 1 && s[7] == 5 && sub[0] == 11) return ID_AUTHENTICATED;
    if (s[1] == 1 && s[7] == 5 && sub[0] == 4 && session) return ID_INTERACTIVE;
    if (s[1] == 3 && s[7] == 5 && sub[0] == 5 && !sub[1] && session && sub[2] == session) return ID_LOGON;
    if (s[1] != 2) return 0;
    if (s[7] == 5 && sub[0] == 32 && sub[1] == 544 && administrator(principal)) return ID_ADMINISTRATORS;
    if (s[7] == 22 && sub[0] == 1 && sub[1] == (principal & 65535)) return ID_USER;
    if (s[7] == 22 && sub[0] == 2 && sub[1] == principal >> 16) return ID_GROUP;
    return 0;
}

static uint64_t process_limits(uintptr_t process) {
    return WxeRestrict(LIMITS_PROCESS, process, 0) & ~VALID;
}

static void set_limits(uintptr_t handle, uint64_t limits, u32 live) {
    enter();
    Token *token = &tokens[handle % MAX_TOKENS];
    if (token->handle == handle) {
        token->live = live;
        for (u32 i = 0; i < MAX_TOKENS; ++i)
            if (tokens[i].handle && tokens[i].object == token->object) tokens[i].limits = limits;
    }
    leave();
}

static void set_acl(uintptr_t handle, u32 *acl) {
    enter();
    Token *token = &tokens[handle % MAX_TOKENS];
    if (token->handle == handle)
        for (u32 i = 0; i < MAX_TOKENS; ++i)
            if (tokens[i].handle && tokens[i].object == token->object) tokens[i].acl = acl;
    leave();
}

int WIN(CreateRestrictedToken, 36) CreateRestrictedToken(uintptr_t handle, u32 flags, u32 disabled, const SidAttributes *sids,
                          u32 deleted, const void *privileges, u32 restricted, const SidAttributes *restricting, uintptr_t *out) {
    enum { DISABLE_MAX_PRIVILEGE = 1, SANDBOX_INERT = 2, LUA_TOKEN = 4 };
    if (!out || (disabled && !sids) || (deleted && !privileges) || (restricted && !restricting)) return error(87);
    *out = 0;
    Token token;
    if (!lookup(handle, &token)) return error(6);
    if (!(token.rights & 2)) return error(5);
    // WRITE_RESTRICTED would check reads only once. The kernel has no such mode.
    if (flags & ~(u32)(DISABLE_MAX_PRIVILEGE | SANDBOX_INERT | LUA_TOKEN)) return error(50);
    uint64_t limits = 0x4000ull << 32;
    for (u32 i = 0; i < disabled; ++i) limits |= identity_of((const u8 *)sids[i].sid, token.principal, token.session);
    if (restricted) limits |= HAS_ONLY;
    for (u32 i = 0; i < restricted; ++i)
        limits |= (uint64_t)identity_of((const u8 *)restricting[i].sid, token.principal, token.session) << 8;
    if (flags & LUA_TOKEN) limits = both(limits, 0x2000ull << 32 | ID_ADMINISTRATORS);
    // DISABLE_MAX_PRIVILEGE and LUA_TOKEN keep SeChangeNotifyPrivilege.
    const u32 *entry = privileges;
    for (u32 i = 0; i < deleted; ++i)
        if (entry[3 * i] == CHANGE_NOTIFY && !entry[3 * i + 1]) token.traverse = 0;
    if (!allocate(token.principal, token.rights, token.type, token.level, token.session, out)) return 0;
    set_limits(*out, both(token.limits, limits), 0);
    set_traverse(*out, token.traverse);
    set_acl(*out, token.acl);
    return 1;
}

int WIN(IsTokenRestricted, 4) IsTokenRestricted(uintptr_t handle) {
    Token token;
    if (!lookup(handle, &token)) return error(6);
    SetLastError(0);
    return !!(token.limits & HAS_ONLY);
}

int WIN(SetTokenInformation, 16) SetTokenInformation(uintptr_t handle, u32 kind, const void *info, u32 length) {
    enum { DEFAULT_DACL = 6, SESSION = 12, INTEGRITY_LEVEL = 25, ADJUST_DEFAULT = 0x80 };
    Token token;
    if (!lookup(handle, &token)) return error(6);
    if (kind == SESSION) { // A process stays in the session it was started in.
        if (!info || length < sizeof(u32)) return error(24);
        return *(const u32 *)info == token.session ? 1 : error(1314);
    }
    if (!(token.rights & ADJUST_DEFAULT)) return error(5);
    if (token.borrowed) return error(50);
    if (kind == DEFAULT_DACL) {
        // Kept with the token and returned again. New objects do not use it,
        // they get the standard access of user and administrators.
        const u32 *acl = info && length >= sizeof(uintptr_t) ? *(const u32 *const *)info : NULL;
        if (!acl || (acl[0] & 0xffff) - 2 > 2 || acl[0] >> 16 < 8 || acl[0] >> 16 & 3) return error(1336);
        u32 *copy = sid_alloc(acl[0] >> 16);
        if (!copy) return error(8);
        for (u32 i = 0; i < acl[0] >> 18; ++i) copy[i] = acl[i];
        set_acl(handle, copy);
        return 1;
    }
    if (kind != INTEGRITY_LEVEL) return error(50);
    if (!info || length < sizeof(SidAttributes)) return error(24);
    const u8 *label = (const u8 *)((const SidAttributes *)info)->sid;
    if (!label || label[0] != 1 || label[1] != 1 || label[7] != 16) return error(1337);
    u32 level = *(const u32 *)(label + 8);
    if (level > limits_level(token.limits, token.principal)) return error(1314);
    uint64_t limits = both(token.limits, (uint64_t)level << 32);
    if (token.live && !WxeRestrict(TIGHTEN_PROCESS, 0, (uint64_t)level << 32)) return 0;
    set_limits(handle, limits, token.live);
    return 1;
}

// SetThreadToken for the first thread of a process this one has created
static int run_first_thread(uintptr_t thread, uintptr_t handle) {
    Token token = {0};
    if (!handle) return error(50);
    if (!lookup(handle, &token)) return error(6);
    if (token.type != 2) return error(1349);
    if (!(token.rights & 4)) return error(5);
    u32 current;
    if (!WxeCurrentPrincipal(&current) || current != token.principal) return error(5);
    uintptr_t process = wxe_child_owner(thread, 0x200);
    if (!process) return 0;
    int ok = WxeRestrict(RUN_FIRST_THREAD, process, token.limits | token.level << ACTING_SHIFT) != 0;
    u32 code = ok ? 0 : GetLastError();
    dispatch_close(process);
    return ok ? 1 : error(code);
}

// The token run_first_thread gave, as long as the thread has not reverted
static int open_first_thread(uintptr_t thread, u32 access, uintptr_t *out) {
    uintptr_t process = wxe_child_owner(thread, 0x1000);
    if (!process) return 0;
    uint64_t limits = WxeRestrict(LIMITS_FIRST_THREAD, process, 0);
    u32 code = limits ? 0 : GetLastError(), level = limits >> ACTING_SHIFT & 3, principal;
    dispatch_close(process);
    if (!limits) return error(code);
    if (!level) return error(1008); // ERROR_NO_TOKEN
    if (!WxeCurrentPrincipal(&principal)) return error(5);
    if (!allocate(principal, access, 2, level, own_session(), out)) return 0;
    set_limits(*out, limits & ~(VALID | 3ull << ACTING_SHIFT), 0);
    return 1;
}

// CreateProcessAsUser needs TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY.
int wxe_own_primary_token(uintptr_t handle, uint64_t *limits) {
    Token token;
    u32 current;
    if (!lookup(handle, &token)) return error(6);
    if ((token.rights & 9) != 9) return error(5);
    if (token.type != 1) return error(1309); // ERROR_BAD_TOKEN_TYPE
    // A new process gets the account of this one, also while a thread acts for a user.
    if (!process_identity(&current) || current != token.principal) return error(1314);
    *limits = token.limits;
    return 1;
}
