// SPDX-License-Identifier: MIT
// Terminal Services view of the one interactive anyOS desktop, and thread
// impersonation of the process identity. Session 0 holds the services, as
// in Windows. Session numbers follow the login generation of the desktop.
#pragma once
DISPATCH_IMPORT int __stdcall GetComputerNameW(u16 *, u32 *);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);

typedef struct {
    u32 id, principal;
    char account[256]; // name, NUL, optional directory domain
} Desktop;
typedef struct {
    u32 id;
    const u16 *station;
    u32 state;
} SessionInfo;
enum { WTS_ACTIVE = 0, WTS_DISCONNECTED = 4, TOKEN_LOGON_RIGHTS = 0x2000f };

static int desktop_query(Desktop *out) {
    for (u32 i = 0; i < sizeof *out; ++i)
        ((volatile char *)out)[i] = 0;
#ifdef _M_IX86
    int ok = wxe_call(0x2ab, U(out), 0x80000102u, 0, 0) == 1;
#else
    int ok = WxeLocalUserName((char *)out, 0x80000102u) == 1;
#endif
    out->account[255] = 0;
    return ok && out->id;
}
static int desktop_owner(u32 principal) {
    Desktop desktop;
    return desktop_query(&desktop) && desktop.principal == principal;
}
static u32 own_session(void) {
#ifdef _M_IX86
    return DWORD(DWORD(teb() + 0x30) + 0x1d4);
#else
    const uint8_t *peb;
    __asm__("movq %%gs:0x60, %0" : "=r"(peb));
    return *(const u32 *)(peb + 0x2c0);
#endif
}

// Services learn about logons from their dispatcher, see service_dispatch.h.
u32 wxe_desktop_session(void) {
    Desktop desktop;
    return desktop_query(&desktop) ? desktop.id : 0;
}
u32 WIN(WTSGetActiveConsoleSessionId, 0) WTSGetActiveConsoleSessionId(void) {
    u32 id = wxe_desktop_session();
    return id ? id : ~0u;
}
void WIN(WTSFreeMemory, 4) WTSFreeMemory(void *memory) {
    if (memory)
        sid_free(memory);
}

// A service cannot open a window on the desktop yet.
int WIN(WTSSendMessageW, 40)
WTSSendMessageW(uintptr_t server, u32 session, const u16 *title, u32 title_bytes, const u16 *text, u32 text_bytes,
                u32 style, u32 seconds, u32 *answer, int wait) {
    (void)server, (void)session, (void)title, (void)title_bytes, (void)text, (void)text_bytes;
    (void)style, (void)seconds, (void)wait;
    if (answer) *answer = 0;
    SetLastError(50);
    return 0;
}

int WIN(WTSEnumerateSessionsW, 20)
WTSEnumerateSessionsW(uintptr_t server, u32 reserved, u32 version, SessionInfo **out, u32 *count) {
    static const u16 names[] = L"Services\0Console";
    if (!out || !count || reserved || version != 1)
        return error(87);
    if (server)
        return error(50); // Only WTS_CURRENT_SERVER_HANDLE.
    u32 id = wxe_desktop_session(), n = 1 + (id != 0);
    SessionInfo *list = sid_alloc(n * sizeof *list + sizeof names);
    if (!list)
        return error(8);
    // One allocation, WTSFreeMemory releases the names with the records.
    u16 *text = (u16 *)(list + n);
    for (u32 i = 0; i < sizeof names / 2; ++i)
        text[i] = names[i];
    list[0] = (SessionInfo){0, text, WTS_DISCONNECTED};
    if (id)
        list[1] = (SessionInfo){id, text + 9, WTS_ACTIVE};
    *out = list;
    *count = n;
    return 1;
}

int WIN(WTSQuerySessionInformationW, 20)
WTSQuerySessionInformationW(uintptr_t server, u32 id, u32 kind, void **out, u32 *bytes) {
    if (!out || !bytes)
        return error(87);
    if (server)
        return error(50);
    if (id == ~0u)
        id = own_session();
    Desktop desktop;
    int active = desktop_query(&desktop) && desktop.id == id;
    if (id && !active)
        return error(2);
    u16 text[257];
    u32 size = 0, number = 0, units = 257;
    text[0] = 0;
    switch (kind) {
    case 4: // WTSSessionId
        number = id;
        size = 4;
        break;
    case 8: // WTSConnectState
        number = active ? WTS_ACTIVE : WTS_DISCONNECTED;
        size = 4;
        break;
    case 16: // WTSClientProtocolType, the console
        size = 2;
        break;
    case 10: // WTSClientName, empty on the console
        break;
    case 6: { // WTSWinStationName
        const u16 *name = active ? L"Console" : L"Services";
        for (u32 i = 0; i < 9 && (text[i] = name[i]); ++i) {}
        break;
    }
    case 5: // WTSUserName
    case 7: // WTSDomainName
        if (!active)
            break; // No user in the services session.
        {
            u32 n = 0;
            while (desktop.account[n]) ++n;
            const char *domain = n < 255 ? desktop.account + n + 1 : "";
            if (kind == 7 && !*domain) {
                if (!GetComputerNameW(text, &units))
                    return 0;
                break;
            }
            // Directory accounts are stored as user@realm.
            if (*domain)
                for (u32 i = 0; i < n; ++i)
                    if (desktop.account[i] == '@') desktop.account[i] = 0;
            if (!MultiByteToWideChar(65001, 0, kind == 7 ? domain : desktop.account, -1, text, 257))
                return 0;
        }
        break;
    default:
        return error(50);
    }
    const void *source = &number;
    if (!size) {
        while (text[size++]) {}
        size *= 2;
        source = text;
    }
    char *copy = sid_alloc(size);
    if (!copy)
        return error(8);
    for (u32 i = 0; i < size; ++i)
        copy[i] = ((const char *)source)[i];
    *out = copy;
    *bytes = size;
    return 1;
}

typedef struct {
    u32 id;
    const char *station;
    u32 state;
} SessionInfoA;

int WIN(WTSEnumerateSessionsA, 20)
WTSEnumerateSessionsA(uintptr_t server, u32 reserved, u32 version, SessionInfoA **out, u32 *count) {
    SessionInfo *list;
    if (!WTSEnumerateSessionsW(server, reserved, version, out ? &list : NULL, count))
        return 0;
    // The names of the stations are plain letters. They become shorter in place.
    for (u32 i = 0; i < *count; ++i) {
        const u16 *wide = list[i].station;
        char *text = (char *)wide;
        for (u32 j = 0; (text[j] = (char)wide[j]); ++j) {}
    }
    *out = (SessionInfoA *)list;
    return 1;
}

int WIN(WTSQuerySessionInformationA, 20)
WTSQuerySessionInformationA(uintptr_t server, u32 id, u32 kind, void **out, u32 *bytes) {
    void *wide;
    if (!WTSQuerySessionInformationW(server, id, kind, out ? &wide : NULL, bytes))
        return 0;
    if (kind != 5 && kind != 6 && kind != 7 && kind != 10) {
        *out = wide;
        return 1;
    }
    int size = WideCharToMultiByte(0, 0, wide, -1, NULL, 0, NULL, NULL);
    char *text = size > 0 ? sid_alloc(size) : NULL;
    int ok = text && WideCharToMultiByte(0, 0, wide, -1, text, size, NULL, NULL) > 0;
    sid_free(wide);
    if (!ok) {
        if (text) sid_free(text);
        return error(8);
    }
    *out = text;
    *bytes = size;
    return 1;
}

// Windows reserves this call for LocalSystem. The token names the logged on
// user. It opens no anyOS permission of that user, like all WXE tokens.
int WIN(WTSQueryUserToken, 8) WTSQueryUserToken(u32 id, uintptr_t *out) {
    if (!out)
        return error(87);
    *out = 0;
    u32 caller;
    if (!WxeCurrentPrincipal(&caller) || !administrator(caller))
        return error(1314); // ERROR_PRIVILEGE_NOT_HELD
    if (id == ~0u)
        id = own_session();
    if (!id)
        return error(1008); // ERROR_NO_TOKEN
    Desktop desktop;
    if (!desktop_query(&desktop) || desktop.id != id)
        return error(2);
    return allocate(desktop.principal, TOKEN_LOGON_RIGHTS, 1, 0, id, out);
}

int WIN(DuplicateTokenEx, 24)
DuplicateTokenEx(uintptr_t handle, u32 access, const void *attributes, u32 level, u32 type, uintptr_t *out) {
    (void)attributes; // Token handles are process-local and never inherited.
    if (!out || (type != 1 && type != 2) || level > 3)
        return error(87);
    *out = 0;
    Token token;
    if (!lookup(handle, &token))
        return error(6);
    if (!(token.rights & 2))
        return error(5);
    // Delegation and anonymous tokens do not exist here. An impersonation
    // token cannot gain a level, not even on the way to a primary token.
    if (type == 2 && level != 1 && level != 2)
        return error(1346);
    if (token.type == 2 && (type == 1 ? token.level < 2 : level > token.level))
        return error(1346);
    u32 current;
    if (!WxeCurrentPrincipal(&current) || (current != token.principal && !administrator(current)))
        return error(5);
    // A service that is not the system account only acts for its callers. It
    // gets nothing from them that could start a program.
    if (type == 1 && (!process_identity(&current) || ((current & 0xffff) && current != token.principal)))
        return error(5);
    if (!access)
        access = token.rights;
    const u32 known = 0xf01ff; // TOKEN_ALL_ACCESS
    access = requested(access, known);
    if (access & ~known)
        return error(5);
    return duplicate(&token, access, type, type == 2 ? level : 0, out);
}

// A thread takes the identity its process has. A service of the system
// account can also act as another user, and the kernel then checks that
// user's rights. Any other program fails, as on Windows without the
// impersonate privilege.
// `call` is the RPC call that may lend its rights, 0 for any of that user.
static int impersonate(const Token *token, u32 level, u32 call) {
    u32 own;
    if (!process_identity(&own))
        return error(5);
    if (own != token->principal) {
        const uint64_t result = WxeRestrict(RUN_AS_USER, token->principal | (uint64_t)call << 32, token->limits | (uint64_t)level << ACTING_SHIFT);
        if (result == 2 && !token->principal) {
            *thread_level() = NAMES_ROOT | (wxe_thread_is_limited() ? 1 : level);
            return 1;
        }
        if (result != 1) {
            if (result) WxeRestrict(RUN_AS_PROCESS, 0, 0);
            return error(5);
        }
    } else if (!WxeRestrict(RUN_AS_PROCESS, 0, 0) || !WxeRestrict(RUN_THREAD, 0, token->limits)) {
        return 0;
    }
    *thread_level() = level | token->session << SESSION_SHIFT;
    return 1;
}
int wxe_impersonate_caller(u32 principal, uint64_t limits, u32 level) {
    const Token token = {.principal = principal, .limits = limits, .session = own_session()};
    // The client of a pipe made no RPC call. One that is open by chance must
    // not decide whether this works, so name one that does not exist.
    return impersonate(&token, level, ~0u);
}
int WIN(ImpersonateLoggedOnUser, 4) ImpersonateLoggedOnUser(uintptr_t handle) {
    Token token;
    if (!lookup(handle, &token))
        return error(6);
    u32 need = token.type == 1 ? 10 : 12;
    if ((token.rights & need) != need)
        return error(5);
    return impersonate(&token, token.type == 1 ? 2 : token.level, wxe_rpc_call_number());
}
int WIN(SetThreadToken, 8) SetThreadToken(const uintptr_t *thread, uintptr_t handle) {
    if (thread && wxe_is_child(*thread)) return run_first_thread(*thread, handle);
    if (thread && *thread != UINTPTR_MAX - 1)
        return error(6);
    if (!handle) return RevertToSelf();
    Token token;
    if (!lookup(handle, &token))
        return error(6);
    if (token.type != 2)
        return error(1349); // ERROR_BAD_TOKEN_TYPE
    if (!(token.rights & 4))
        return error(5);
    return impersonate(&token, token.level, wxe_rpc_call_number());
}
