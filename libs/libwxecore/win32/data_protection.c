// SPDX-License-Identifier: MIT
// CryptProtectData and the sealed blocks behind it, see data_protection.h.
#include "data_protection.h"
#include <bearssl.h>
typedef uint8_t u8;
#ifdef _M_IX86
static u32 WxeUserKey(void *key, u32 kind) { return wxe_call(0x316, U(key), kind, 0, 0); }
#else
DISPATCH_IMPORT u32 WxeUserKey(void *, u32);
#endif
DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(uintptr_t, u32, void *);
extern void *__stdcall LocalAlloc(u32, size_t);
DISPATCH_IMPORT void *__stdcall LocalFree(void *);
extern uint8_t __stdcall SystemFunction036(void *, u32);
extern void *memcpy(void *, const void *, size_t);

static void *take(size_t n) { return HeapAlloc(GetProcessHeap(), 8, n); }
static void give(void *p) {
    if (p) HeapFree(GetProcessHeap(), 0, p);
}
static int fail(u32 code) {
    SetLastError(code);
    return 0;
}
static void wipe(void *p, size_t n) {
    for (volatile u8 *b = p; n--;) *b++ = 0;
}
static u32 units(const u16 *s) {
    u32 n = 0;
    while (s && s[n]) ++n;
    return n;
}

typedef struct { u8 magic[8]; u32 version, kind; u8 salt[16]; u32 name, size; } Header;
static const u8 magic[8] = "WXEdata";
enum { TAG = 32, LIMIT = 64 << 20 };
static u32 derive(const Header *h, const Blob *entropy, u8 purpose, u8 out[32]) {
    u8 master[32];
    if (WxeUserKey(master, h->kind)) return 1312;
    br_hmac_key_context key;
    br_hmac_context mac;
    br_hmac_key_init(&key, &br_sha256_vtable, master, sizeof master);
    br_hmac_init(&mac, &key, 0);
    br_hmac_update(&mac, h->salt, sizeof h->salt);
    br_hmac_update(&mac, &purpose, 1);
    if (entropy && entropy->size) br_hmac_update(&mac, entropy->data, entropy->size);
    br_hmac_out(&mac, out);
    wipe(master, sizeof master);
    wipe(&key, sizeof key);
    return 0;
}
static u32 crypt(const Header *h, const Blob *entropy, u8 *data) {
    static const u8 iv[12];
    u8 key[32];
    br_aes_ct64_ctr_keys aes;
    u32 error = derive(h, entropy, 1, key);
    if (error) return error;
    br_aes_ct64_ctr_init(&aes, key, sizeof key);
    br_aes_ct64_ctr_run(&aes, iv, 0, data, h->size);
    wipe(key, sizeof key);
    wipe(&aes, sizeof aes);
    return 0;
}
static u32 tag(const Header *h, const Blob *entropy, u8 out[TAG]) {
    u8 secret[32];
    u32 error = derive(h, entropy, 2, secret);
    if (error) return error;
    br_hmac_key_context key;
    br_hmac_context mac;
    br_hmac_key_init(&key, &br_sha256_vtable, secret, sizeof secret);
    br_hmac_init(&mac, &key, 0);
    br_hmac_update(&mac, h, sizeof *h + h->name + h->size);
    br_hmac_out(&mac, out);
    wipe(secret, sizeof secret);
    wipe(&key, sizeof key);
    return 0;
}
u32 wxe_seal(u32 kind, const Blob *entropy, const void *name, u32 name_size, const Blob *in, void *(*get)(size_t), Blob *out) {
    if (in->size > LIMIT || name_size > LIMIT) return 87;
    u32 total = sizeof(Header) + name_size + in->size + TAG;
    Header *h = get(total);
    if (!h) return 8;
    *h = (Header){.version = 1, .kind = kind, .name = name_size, .size = in->size};
    memcpy(h->magic, magic, 8);
    u8 *body = (u8 *)(h + 1);
    memcpy(body, name, name_size);
    memcpy(body + name_size, in->data, in->size);
    *out = (Blob){total, (u8 *)h};
    if (!SystemFunction036(h->salt, sizeof h->salt)) return 1312;
    u32 error = crypt(h, entropy, body + name_size);
    return error ? error : tag(h, entropy, body + name_size + in->size);
}
u32 wxe_unseal(Blob sealed, const Blob *entropy, const u8 **name, u32 *name_size, Blob *out, u32 *kind) {
    Header *h = (Header *)sealed.data;
    u8 want[TAG], different = 0;
    if (sealed.size < sizeof *h + TAG || h->version != 1 || h->kind > MACHINE || h->name > LIMIT || h->size > LIMIT ||
        sealed.size != sizeof *h + h->name + h->size + TAG) return 13;
    for (u32 j = 0; j < 8; ++j) different |= h->magic[j] ^ magic[j];
    if (different) return 13;
    *kind = h->kind;
    u8 *body = (u8 *)(h + 1);
    u32 error = tag(h, entropy, want);
    if (error) return error;
    for (u32 j = 0; j < TAG; ++j) different |= want[j] ^ body[h->name + h->size + j];
    if (different) return 13;
    *name = body;
    *name_size = h->name;
    *out = (Blob){h->size, body + h->name};
    return crypt(h, entropy, out->data);
}

typedef struct { u32 size, flags; uintptr_t window; const u16 *text; } Prompt;
static void *local(size_t n) { return LocalAlloc(0x40, n); }
int WIN(CryptProtectData, 28) CryptProtectData(const Blob *in, const u16 *name, const Blob *entropy, void *reserved, const Prompt *prompt, u32 flags, Blob *out) {
    if (!in || !out || reserved || (in->size && !in->data) || (entropy && entropy->size && !entropy->data)) return fail(87);
    if (prompt && prompt->flags) return fail(50);  // asking the user before each use
    if (flags & ~0x15u) return fail(87);           // no UI, machine, audit
    Blob sealed = {0};
    u32 error = wxe_seal(flags & 4 ? MACHINE : USER, entropy, name ? name : L"", (units(name) + 1) * 2, in, local, &sealed);
    if (error) {
        LocalFree(sealed.data);
        return fail(error);
    }
    *out = sealed;
    return 1;
}
int WIN(CryptUnprotectData, 28) CryptUnprotectData(const Blob *in, u16 **name, const Blob *entropy, void *reserved, const Prompt *prompt, u32 flags, Blob *out) {
    (void)prompt, (void)flags; // nothing here ever asks or shows anything
    if (!in || !out || reserved || !in->data || (entropy && entropy->size && !entropy->data)) return fail(87);
    if (name) *name = NULL;
    if (in->size > 2u * LIMIT) return fail(13);
    Blob work = {in->size, take(in->size + 1)}, plain;
    const u8 *text;
    u32 kind, size = 0, error = 8;
    if (work.data) {
        memcpy(work.data, in->data, in->size);
        error = wxe_unseal(work, entropy, &text, &size, &plain, &kind);
    }
    if (!error) {
        u8 *data = local(plain.size + 1);
        u16 *copy = name ? local(size + 2) : NULL;
        if (!data || (name && !copy)) {
            LocalFree(data);
            LocalFree(copy);
            error = 8;
        } else {
            memcpy(data, plain.data, plain.size);
            *out = (Blob){plain.size, data};
            if (name) memcpy(copy, text, size), *name = copy;
        }
    }
    if (work.data) wipe(work.data, work.size);
    give(work.data);
    return error ? fail(error) : 1;
}
