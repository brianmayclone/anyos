// SPDX-License-Identifier: MIT
// SspiEncodeStringsAsAuthIdentity and its relatives: a name, a domain and a
// password in one block of memory. The block is wiped before it is freed.
#include "dispatcher.h"
#ifdef _M_IX86
#define CDECL __cdecl
#else
#define CDECL
#endif
extern void *CDECL malloc(size_t);
extern void CDECL free(void *);

enum { OOM = 0x80090300u, BAD_ARG = 0x80070057u, UNICODE_TEXT = 2, MOST = 1u << 16, CRED_GENERIC = 1, CRED_DOMAIN = 2 };
// SEC_WINNT_AUTH_IDENTITY_W, with the texts behind it. The size in front tells
// how much there is to wipe.
typedef struct { u16 *user; u32 user_units; u16 *domain; u32 domain_units; u16 *password; u32 password_units, flags; } Identity;
typedef struct { size_t bytes; } Front;
_Static_assert(sizeof(Front) <= 16, "the front fits before an aligned block");

static void *take(size_t bytes) {
    char *at = malloc(bytes + 16);
    if (!at) return NULL;
    ((Front *)at)->bytes = bytes;
    return at + 16;
}
static void wipe(void *block) {
    if (!block) return;
    volatile uint8_t *at = block;
    for (size_t n = ((Front *)((char *)block - 16))->bytes; n; --n) *at++ = 0;
}
static void give(void *block) {
    if (!block) return;
    wipe(block);
    free((char *)block - 16);
}
static size_t length(const u16 *s) {
    size_t n = 0;
    while (s && s[n]) ++n;
    return n;
}
static u16 *copy(const u16 *s, size_t n) {
    u16 *out = take((n + 1) * 2);
    if (!out) return NULL;
    if (n) __builtin_memcpy(out, s, n * 2);
    out[n] = 0;
    return out;
}

u32 WIN(SspiEncodeStringsAsAuthIdentity, 16)
SspiEncodeStringsAsAuthIdentity(const u16 *user, const u16 *domain, const u16 *password, void **out) {
    if (!out) return BAD_ARG;
    *out = NULL;
    if (!user && !domain && !password) return BAD_ARG;
    const u16 *from[3] = {user, domain, password};
    size_t n[3], all = 0;
    for (int i = 0; i < 3; ++i) {
        n[i] = length(from[i]);
        if (n[i] > MOST) return BAD_ARG;
        all += n[i] + 1;
    }
    Identity *id = take(sizeof *id + all * 2);
    if (!id) return OOM;
    u16 *at = (u16 *)(id + 1), *text[3];
    for (int i = 0; i < 3; ++i) {
        if (n[i]) __builtin_memcpy(at, from[i], n[i] * 2);
        at[n[i]] = 0;
        text[i] = from[i] ? at : NULL;
        at += n[i] + 1;
    }
    *id = (Identity){text[0], (u32)n[0], text[1], (u32)n[1], text[2], (u32)n[2], UNICODE_TEXT};
    *out = id;
    return 0;
}
u32 WIN(SspiEncodeAuthIdentityAsStrings, 16)
SspiEncodeAuthIdentityAsStrings(const Identity *id, u16 **user, u16 **domain, u16 **password) {
    u16 **out[3] = {user, domain, password};
    for (int i = 0; i < 3; ++i) if (out[i]) *out[i] = NULL;
    if (!id || !(id->flags & UNICODE_TEXT)) return BAD_ARG;
    const u16 *from[3] = {id->user, id->domain, id->password};
    const u32 n[3] = {id->user_units, id->domain_units, id->password_units};
    for (int i = 0; i < 3; ++i) {
        if (!out[i] || !from[i]) continue;
        if ((*out[i] = copy(from[i], n[i]))) continue;
        while (i--) if (out[i]) give(*out[i]), *out[i] = NULL;
        return OOM;
    }
    return 0;
}
u32 WIN(SspiCopyAuthIdentity, 8) SspiCopyAuthIdentity(const Identity *id, void **out) {
    if (!out) return BAD_ARG;
    *out = NULL;
    u16 *user, *domain, *password;
    u32 hr = SspiEncodeAuthIdentityAsStrings(id, &user, &domain, &password);
    if (!hr) hr = SspiEncodeStringsAsAuthIdentity(user, domain, password, out);
    give(user);
    give(domain);
    give(password);
    return hr;
}
void WIN(SspiZeroAuthIdentity, 4) SspiZeroAuthIdentity(Identity *id) {
    if (!id) return;
    u16 *text[3] = {id->user, id->domain, id->password};
    u32 n[3] = {id->user_units, id->domain_units, id->password_units};
    for (int i = 0; i < 3; ++i)
        for (volatile u16 *at = text[i]; at && n[i]; --n[i]) *at++ = 0;
}
void WIN(SspiFreeAuthIdentity, 4) SspiFreeAuthIdentity(void *id) { give(id); }
void WIN(SspiLocalFree, 4) SspiLocalFree(void *block) { give(block); }

// What CredWrite stores for a server: the password and the name of the user.
u32 WIN(SspiPrepareForCredWrite, 28)
SspiPrepareForCredWrite(const Identity *id, const u16 *target, u32 *kind, u16 **name, u16 **user, void **blob, u32 *bytes) {
    if (name) *name = NULL;
    if (user) *user = NULL;
    if (blob) *blob = NULL;
    if (!id || !kind || !name || !user || !blob || !bytes || !(id->flags & UNICODE_TEXT)) return BAD_ARG;
    size_t domain = id->domain ? id->domain_units : 0, own = id->user ? id->user_units : 0;
    size_t secret = id->password ? id->password_units : 0;
    *kind = target ? CRED_DOMAIN : CRED_GENERIC;
    *bytes = (u32)secret * 2;
    u16 *whole = take((domain + own + 2) * 2);
    if (target) *name = copy(target, length(target));
    *blob = copy(id->password, secret);
    if (!whole || !*blob || (target && !*name)) {
        give(whole), give(*name), give(*blob);
        *name = NULL, *blob = NULL;
        return OOM;
    }
    if (domain) __builtin_memcpy(whole, id->domain, domain * 2), whole[domain++] = '\\';
    if (own) __builtin_memcpy(whole + domain, id->user, own * 2);
    whole[domain + own] = 0;
    *user = whole;
    return 0;
}
