// SPDX-License-Identifier: MIT
// CryptoAPI providers for RSA and AES. Keys live in the process: a context
// without a name works, a named persistent key container is not available and
// reports that it does not exist. Included by bcrypt.c, which owns the digests.
#ifndef _M_IX86
typedef uint8_t u8;
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
#else
u32 __stdcall GetProcessHeap(void);
void *__stdcall HeapAlloc(u32, u32, u32);
int __stdcall HeapFree(u32, u32, void *);
#endif

enum {
    RSA_FULL = 1,
    RSA_AES = 24,
    ALG_MD5 = 0x8003,
    ALG_SHA1,
    ALG_SSL3 = 0x8008, // MD5 and SHA-1 of a TLS handshake, set by the caller
    ALG_HMAC,
    ALG_SHA256 = 0x800c,
    ALG_SHA384,
    ALG_SHA512,
    RSA_SIGN = 0x2400,
    RSA_KEYX = 0xa400,
    ALG_DES = 0x6601,
    ALG_RC2,
    ALG_3DES,
    AES_128 = 0x660e,
    AES_192,
    AES_256,
    EXPORTABLE = 1,
    CAPI_HANDLE = 6,
    CAPI_PARAMETER = 87,
    CAPI_MORE = 234,
    NTE_HASH = 0x80090002u,
    NTE_KEY = 0x80090003u,
    NTE_LEN = 0x80090004u,
    NTE_DATA = 0x80090005u,
    NTE_SIGNATURE = 0x80090006u,
    NTE_ALGID = 0x80090008u,
    NTE_FLAGS = 0x80090009u,
    NTE_TYPE = 0x8009000au,
    NTE_KEY_STATE = 0x8009000bu,
    NTE_HASH_STATE = 0x8009000cu,
    NTE_NO_KEY = 0x8009000du,
    NTE_NO_PROVIDER = 0x80090013u,
    NTE_KEYSET = 0x80090016u,
    NTE_FAIL = 0x80090020u,
};
#define VERIFY_ONLY 0xf0000000u

static int capi_error(u32 code) {
    SetLastError(code);
    return 0;
}

// Providers, keys and hashes share one table. A handle names its slot and a
// counter, so that a closed handle is never valid again soon. Work happens on
// a referenced object without the lock.
enum { PROVIDER = 1, KEY, HASH, CAPI_SLOTS = 4096 };
typedef struct {
    u32 kind, refs;
    uintptr_t id;
    uintptr_t provider; // handle of the owner, for keys and hashes
    u32 bytes;
} Object;
typedef struct {
    Object o;
    u32 type;
    u32 strong; // the enhanced providers know more than the base provider
    struct Key *user[2]; // AT_KEYEXCHANGE, AT_SIGNATURE
} Provider;
typedef struct Key {
    Object o;
    u32 alg, flags, size;  // size of `data`
    u32 mode;              // 1 CBC, 2 ECB
    u8 start[16], chain[16];
    u8 data[]; // symmetric key bytes, or a complete public or private key blob
} Key;
typedef struct {
    Object o;
    u32 alg, done, size;
    State state;
    u32 key_size;
    u8 value[64];
    u8 key[128];
} LegacyHash;

#ifdef _M_IX86
enum { CAPI_TAG = 0x64000000 };
#else
#define CAPI_TAG 0x5c10000000ULL
#endif
static Object *capi_objects[CAPI_SLOTS];

static void *capi_new(u32 kind, u32 bytes) {
    Object *o = HeapAlloc(GetProcessHeap(), 8, bytes);
    if (o) {
        o->kind = kind;
        o->refs = 1;
        o->bytes = bytes;
    }
    return o;
}
static void capi_drop(void *object) {
    Object *o = object;
    if (!o || __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL))
        return;
    if (o->kind == PROVIDER) {
        capi_drop(((Provider *)o)->user[0]);
        capi_drop(((Provider *)o)->user[1]);
    }
    wipe(o, o->bytes);
    HeapFree(GetProcessHeap(), 0, o);
}
// Takes over the caller's reference, also when it fails.
static int capi_publish(void *object, uintptr_t provider, uintptr_t *out) {
    static u32 next;
    Object *o = object;
    lock();
    for (u32 n = 0; n < CAPI_SLOTS; ++n) {
        u32 i = next++ % CAPI_SLOTS;
        if (capi_objects[i])
            continue;
        o->provider = provider;
        o->id = CAPI_TAG | (uintptr_t)o->kind << 24 | (++generation & 0xfffu) << 12 | i;
        capi_objects[i] = o;
        uintptr_t id = o->id;
        unlock();
        *out = id;
        return 1;
    }
    unlock();
    capi_drop(o);
    return capi_error(8);
}
static void *capi_get(uintptr_t h, u32 kind) {
    lock();
    Object *o = capi_objects[h % CAPI_SLOTS];
    if (!h || !o || o->id != h || o->kind != kind)
        o = NULL;
    else
        __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED);
    unlock();
    return o;
}
static int capi_close(uintptr_t h, u32 kind) {
    lock();
    Object *o = capi_objects[h % CAPI_SLOTS];
    if (!h || !o || o->id != h || o->kind != kind) {
        unlock();
        return capi_error(CAPI_HANDLE);
    }
    capi_objects[h % CAPI_SLOTS] = NULL;
    unlock();
    capi_drop(o);
    return 1;
}
// Common end of the calls below: release up to three objects, then report.
static int capi_done(u32 error, void *a, void *b, void *c) {
    capi_drop(a);
    capi_drop(b);
    capi_drop(c);
    return error ? capi_error(error) : 1;
}
// The usual contract of an output buffer. A NULL buffer asks for the size.
static u32 capi_copy(void *out, u32 *count, const void *data, u32 size) {
    u32 room = out ? *count : 0;
    *count = size;
    if (!out)
        return 0;
    if (room < size)
        return CAPI_MORE;
    memcpy(out, data, size);
    return 0;
}

static const struct {
    const u16 *name;
    u32 type, strong;
} capi_providers[] = {
    {L"Microsoft Base Cryptographic Provider v1.0", RSA_FULL, 0},
    {L"Microsoft Enhanced Cryptographic Provider v1.0", RSA_FULL, 1},
    {L"Microsoft Strong Cryptographic Provider", RSA_FULL, 1},
    {L"Microsoft Enhanced RSA and AES Cryptographic Provider", RSA_AES, 1},
};
enum { CAPI_PROVIDERS = sizeof capi_providers / sizeof *capi_providers };
static u32 capi_default(u32 type) { return type == RSA_AES ? 3 : 2; }
static u32 capi_length(const u16 *s) {
    u32 n = 0;
    while (s[n]) ++n;
    return n;
}

static int acquire_context(uintptr_t *out, int has_container, const u16 *name, u32 type, u32 flags) {
    if (!out) return capi_error(CAPI_PARAMETER);
    *out = 0;
    if (type != RSA_AES && type != RSA_FULL) return capi_error(0x80090014u);
    u32 index = capi_default(type);
    if (name && *name) {
        for (index = 0; index < CAPI_PROVIDERS; ++index)
            if (equal(name, capi_providers[index].name)) break;
        if (index == CAPI_PROVIDERS) return capi_error(0x80090019u);
        if (capi_providers[index].type != type) return capi_error(0x8009001bu);
    }
    if (has_container || (flags & VERIFY_ONLY) != VERIFY_ONLY) return capi_error(NTE_KEYSET);
    // CRYPT_SILENT and CRYPT_MACHINE_KEYSET do not matter without a container.
    if (flags & ~(VERIFY_ONLY | 0x60u)) return capi_error(NTE_FLAGS);
    Provider *p = capi_new(PROVIDER, sizeof *p);
    if (!p) return capi_error(8);
    p->type = type;
    p->strong = index;
    return capi_publish(p, 0, out);
}

int WIN(CryptAcquireContextW, 20)
CryptAcquireContextW(uintptr_t *out, const u16 *container, const u16 *name, u32 type, u32 flags) {
    return acquire_context(out, container && *container, name, type, flags);
}

int WIN(CryptAcquireContextA, 20)
CryptAcquireContextA(uintptr_t *out, const char *container, const char *name, u32 type, u32 flags) {
    // All provider names are ASCII. Containers are rejected by any spelling.
    u16 provider[64];
    if (!out) return capi_error(CAPI_PARAMETER);
    if (name) {
        size_t i = 0;
        for (; i + 1 < sizeof provider / sizeof *provider && name[i]; ++i)
            provider[i] = (unsigned char)name[i];
        provider[i] = 0;
    }
    return acquire_context(out, container && *container, name ? provider : NULL, type, flags);
}

int WIN(CryptContextAddRef, 12) CryptContextAddRef(uintptr_t h, u32 *reserved, u32 flags) {
    if (reserved || flags) return capi_error(CAPI_PARAMETER);
    Provider *p = capi_get(h, PROVIDER);
    if (!p) return capi_error(CAPI_HANDLE);
    lock();
    p->o.bytes += 1u << 24; // open references of the caller beyond the first
    unlock();
    return capi_done(0, p, NULL, NULL);
}

int WIN(CryptReleaseContext, 8) CryptReleaseContext(uintptr_t h, u32 flags) {
    if (flags) return capi_error(NTE_FLAGS);
    Provider *p = capi_get(h, PROVIDER);
    if (!p) return capi_error(CAPI_HANDLE);
    lock();
    int last = p->o.bytes < 1u << 24;
    if (!last) p->o.bytes -= 1u << 24;
    unlock();
    capi_drop(p);
    if (!last) return 1;
    // Keys and hashes end with their provider.
    for (u32 i = 0; i < CAPI_SLOTS; ++i) {
        lock();
        Object *o = capi_objects[i];
        if (o && o->provider == h) capi_objects[i] = NULL;
        else o = NULL;
        unlock();
        capi_drop(o);
    }
    return capi_close(h, PROVIDER);
}

static int enum_provider(u32 index, u32 *reserved, u32 flags, u32 *type, void *name, u32 *bytes, int wide) {
    if (reserved || !type || !bytes) return capi_error(CAPI_PARAMETER);
    if (flags) return capi_error(NTE_FLAGS);
    if (index >= CAPI_PROVIDERS) return capi_error(259);
    const u16 *text = capi_providers[index].name;
    u32 n = capi_length(text) + 1;
    char narrow[64];
    for (u32 i = 0; i < n; ++i) narrow[i] = (char)text[i];
    *type = capi_providers[index].type;
    return capi_done(wide ? capi_copy(name, bytes, text, 2 * n) : capi_copy(name, bytes, narrow, n), NULL, NULL, NULL);
}
int WIN(CryptEnumProvidersW, 24)
CryptEnumProvidersW(u32 index, u32 *reserved, u32 flags, u32 *type, u16 *name, u32 *bytes) {
    return enum_provider(index, reserved, flags, type, name, bytes, 1);
}
int WIN(CryptEnumProvidersA, 24)
CryptEnumProvidersA(u32 index, u32 *reserved, u32 flags, u32 *type, char *name, u32 *bytes) {
    return enum_provider(index, reserved, flags, type, name, bytes, 0);
}
int WIN(CryptGetDefaultProviderW, 20)
CryptGetDefaultProviderW(u32 type, u32 *reserved, u32 flags, u16 *name, u32 *bytes) {
    u32 ignored;
    if (flags != 1 && flags != 2) return capi_error(NTE_FLAGS);
    if (type != RSA_AES && type != RSA_FULL) return capi_error(0x80090017u);
    return enum_provider(capi_default(type), reserved, 0, &ignored, name, bytes, 1);
}

static const struct {
    u32 alg, bits, min, max;
    const char *name, *full;
} capi_algorithms[] = {
    {AES_256, 256, 256, 256, "AES 256", "Advanced Encryption Standard (AES 256)"},
    {AES_192, 192, 192, 192, "AES 192", "Advanced Encryption Standard (AES 192)"},
    {AES_128, 128, 128, 128, "AES 128", "Advanced Encryption Standard (AES 128)"},
    {ALG_3DES, 168, 168, 168, "3DES", "Three Key Triple DES"},
    {ALG_DES, 56, 56, 56, "DES", "Data Encryption Standard (DES)"},
    {ALG_SHA1, 160, 160, 160, "SHA-1", "Secure Hash Algorithm (SHA-1)"},
    {ALG_MD5, 128, 128, 128, "MD5", "Message Digest 5 (MD5)"},
    {ALG_SSL3, 288, 288, 288, "SSL3 SHAMD5", "SSL3 SHAMD5"},
    {ALG_HMAC, 0, 0, 0, "HMAC", "Hugo's MAC (HMAC)"},
    {RSA_SIGN, 2048, 1024, 4096, "RSA_SIGN", "RSA Signature"},
    {RSA_KEYX, 2048, 1024, 4096, "RSA_KEYX", "RSA Key Exchange"},
    {ALG_SHA256, 256, 256, 256, "SHA-256", "Secure Hash Algorithm (SHA-256)"},
    {ALG_SHA384, 384, 384, 384, "SHA-384", "Secure Hash Algorithm (SHA-384)"},
    {ALG_SHA512, 512, 512, 512, "SHA-512", "Secure Hash Algorithm (SHA-512)"},
};
// SHA-2 and AES belong to the RSA and AES provider type.
static int capi_offers(const Provider *p, u32 alg) {
    return p->type == RSA_AES || (alg < ALG_SHA256 && (alg < AES_128 || alg > AES_256));
}

int WIN(CryptGetProvParam, 20)
CryptGetProvParam(uintptr_t h, u32 param, u8 *data, u32 *bytes, u32 flags) {
    static u32 position; // CRYPT_FIRST restarts the only enumeration
    if (!bytes) return capi_error(CAPI_PARAMETER);
    Provider *p = capi_get(h, PROVIDER);
    if (!p) return capi_error(CAPI_HANDLE);
    u32 error = NTE_TYPE, value = 0;
    const u16 *name = capi_providers[p->strong].name;
    char text[64];
    if (param == 1 || param == 22) { // PP_ENUMALGS, PP_ENUMALGS_EX
        struct {
            u32 alg, bits;
            union {
                struct { u32 length; char name[20]; } plain;
                struct { u32 min, max, protocols, length; char name[20]; u32 full_length; char full[40]; } ex;
            } u;
        } entry;
        if (flags & 1) position = 0;
        u32 i = position;
        while (i < sizeof capi_algorithms / sizeof *capi_algorithms && !capi_offers(p, capi_algorithms[i].alg)) ++i;
        if (i >= sizeof capi_algorithms / sizeof *capi_algorithms) return capi_done(259, p, NULL, NULL);
        memset(&entry, 0, sizeof entry);
        entry.alg = capi_algorithms[i].alg;
        entry.bits = capi_algorithms[i].bits;
        const char *s = capi_algorithms[i].name;
        u32 n = 0;
        char *to = param == 1 ? entry.u.plain.name : entry.u.ex.name;
        for (; s[n]; ++n) to[n] = s[n];
        if (param == 1) entry.u.plain.length = n + 1;
        else {
            entry.u.ex.min = capi_algorithms[i].min;
            entry.u.ex.max = capi_algorithms[i].max;
            entry.u.ex.length = n + 1;
            for (n = 0; capi_algorithms[i].full[n]; ++n) entry.u.ex.full[n] = capi_algorithms[i].full[n];
            entry.u.ex.full_length = n + 1;
        }
        error = capi_copy(data, bytes, &entry, param == 1 ? 32 : sizeof entry);
        if (!error && data) position = i + 1;
        return capi_done(error, p, NULL, NULL);
    }
    u32 n = capi_length(name) + 1;
    for (u32 i = 0; i < n; ++i) text[i] = (char)name[i];
    if (param == 4) error = capi_copy(data, bytes, text, n);           // PP_NAME
    else if (param == 6 || param == 36) error = NTE_KEYSET;            // the container has no name
    else {
        error = 0;
        if (param == 16) value = p->type;                              // PP_PROVTYPE
        else if (param == 3) value = 2;                                // PP_IMPTYPE: software
        else if (param == 5) value = 0x200;                            // PP_VERSION
        else if (param == 39) value = 3;                               // PP_KEYSPEC: both kinds
        else error = NTE_TYPE;
        if (!error) error = capi_copy(data, bytes, &value, 4);
    }
    return capi_done(error, p, NULL, NULL);
}
int WIN(CryptSetProvParam, 16) CryptSetProvParam(uintptr_t h, u32 param, const u8 *data, u32 flags) {
    (void)data; (void)flags;
    if (param == 1) return 1; // PP_CLIENT_HWND: no provider shows a window
    Provider *p = capi_get(h, PROVIDER);
    return capi_done(p ? NTE_TYPE : CAPI_HANDLE, p, NULL, NULL);
}

int WIN(CryptGenRandom, 12) CryptGenRandom(uintptr_t h, u32 count, void *out) {
    Provider *p = capi_get(h, PROVIDER);
    u32 error = !p ? CAPI_HANDLE : !out && count ? CAPI_PARAMETER : SystemFunction036(out, count) ? 0 : 31;
    return capi_done(error, p, NULL, NULL);
}

// RSA. BearSSL reads big-endian numbers, all blobs are little-endian.
// PUBLICKEYBLOB: header 8, "RSA1", bits, exponent, modulus. PRIVATEKEYBLOB
// has "RSA2" and adds p, q, dp, dq, q^-1 mod p (half size each) and d.
static void reverse_bytes(u8 *dst, const u8 *src, u32 n) {
    for (u32 i = 0; i < n; i++) dst[i] = src[n - i - 1];
}
static u32 blob_word(const u8 *p) {
    u32 v;
    memcpy(&v, p, 4);
    return v;
}
static u32 key_bytes(const Key *key) { return blob_word(key->data + 12) / 8; }
static int is_rsa(const Key *key) { return key->alg == RSA_KEYX || key->alg == RSA_SIGN; }
static int is_private(const Key *key) { return is_rsa(key) && key->data[0] == 7; }
static int valid_rsa(const u8 *blob, u32 length) {
    if (length < 20) return 0;
    int private = blob[0] == 7;
    u32 bits = blob_word(blob + 12), n = bits / 8, e = blob_word(blob + 16);
    if (blob_word(blob + 8) != (private ? 0x32415352u : 0x31415352u) || bits % 16 || bits < 384 || bits > 4096)
        return 0;
    return length == 20 + n + (private ? 5 * (n / 2) + n : 0) && e >= 3 && (e & 1) && (blob[20] & 1) &&
           (blob[20 + n - 1] & 0x80);
}
// `block` holds a big-endian number of key_bytes().
static int rsa_public(const Key *key, u8 *block) {
    u8 modulus[512], exponent[4];
    u32 n = key_bytes(key);
    reverse_bytes(modulus, key->data + 20, n);
    reverse_bytes(exponent, key->data + 16, 4);
    br_rsa_public_key rsa = {modulus, n, exponent, sizeof exponent};
    return br_rsa_i31_public(block, n, &rsa);
}
static int rsa_private(const Key *key, u8 *block) {
    u8 part[5][256];
    u32 n = key_bytes(key), half = n / 2;
    for (u32 i = 0; i < 5; ++i) reverse_bytes(part[i], key->data + 20 + n + i * half, half);
    br_rsa_private_key rsa = {8 * n, part[0], half, part[1], half, part[2], half, part[3], half, part[4], half};
    int ok = br_rsa_i31_private(block, &rsa);
    wipe(part, sizeof part);
    return ok;
}
// Random bytes for BearSSL come straight from the system.
static void system_rng_init(const br_prng_class **c, const void *p, const void *s, size_t n) {
    (void)c; (void)p; (void)s; (void)n;
}
static void system_rng(const br_prng_class **c, void *out, size_t n) {
    (void)c;
    if (!SystemFunction036(out, (u32)n)) __builtin_trap();
}
static void system_rng_update(const br_prng_class **c, const void *s, size_t n) { (void)c; (void)s; (void)n; }
static const br_prng_class system_rng_class = {sizeof(br_prng_class *), system_rng_init, system_rng, system_rng_update};

static Key *new_key(u32 alg, u32 flags, const void *data, u32 size) {
    Key *key = capi_new(KEY, sizeof *key + size);
    if (!key) return NULL;
    key->alg = alg;
    key->flags = flags;
    key->size = size;
    key->mode = 1;
    if (data) memcpy(key->data, data, size);
    return key;
}
static Key *generate_rsa(u32 alg, u32 bits, u32 flags) {
    u32 n = bits / 8, half = n / 2;
    Key *key = new_key(alg, flags, NULL, 20 + n + 5 * half + n);
    u8 *work = HeapAlloc(GetProcessHeap(), 8, BR_RSA_KBUF_PRIV_SIZE(4096) + BR_RSA_KBUF_PUB_SIZE(4096) + 512);
    u32 ok = 0;
    if (key && work) {
        const br_prng_class *rng = &system_rng_class;
        br_rsa_private_key sk;
        br_rsa_public_key pk;
        u8 *pub = work + BR_RSA_KBUF_PRIV_SIZE(4096), *d = pub + BR_RSA_KBUF_PUB_SIZE(4096);
        if (br_rsa_i31_keygen(&rng, &sk, work, &pk, pub, bits, 65537)) {
            u32 header[5] = {0x0207, alg, 0x32415352, bits, 65537};
            memcpy(key->data, header, sizeof header);
            reverse_bytes(key->data + 20, pk.n, (u32)pk.nlen);
            const u8 *part[5] = {sk.p, sk.q, sk.dp, sk.dq, sk.iq};
            size_t size[5] = {sk.plen, sk.qlen, sk.dplen, sk.dqlen, sk.iqlen};
            for (u32 i = 0; i < 5; ++i) reverse_bytes(key->data + 20 + n + i * half, part[i], (u32)size[i]);
            u32 length = (u32)br_rsa_i31_compute_privexp(d, &sk, 65537);
            reverse_bytes(key->data + 20 + n + 5 * half, d, length);
            ok = length != 0;
        }
    }
    if (work) {
        wipe(work, BR_RSA_KBUF_PRIV_SIZE(4096) + BR_RSA_KBUF_PUB_SIZE(4096) + 512);
        HeapFree(GetProcessHeap(), 0, work);
    }
    if (ok) return key;
    capi_drop(key);
    return NULL;
}

static u32 cipher_bytes(u32 alg) {
    return alg == ALG_DES ? 8 : alg == ALG_3DES ? 24 : alg >= AES_128 && alg <= AES_256 ? 16 + (alg - AES_128) * 8 : 0;
}
static u32 cipher_block(u32 alg) { return alg == ALG_DES || alg == ALG_3DES ? 8 : cipher_bytes(alg) ? 16 : 0; }

// A generated or imported key pair is also the pair of its provider.
static int publish_key(Provider *p, Key *key, uintptr_t h, uintptr_t *out) {
    if (!key) return capi_done(8, p, NULL, NULL);
    if (is_private(key)) {
        u32 slot = key->alg == RSA_SIGN;
        __atomic_add_fetch(&key->o.refs, 1, __ATOMIC_RELAXED);
        lock();
        Key *old = p->user[slot];
        p->user[slot] = key;
        unlock();
        capi_drop(old);
        // The table holds one handle for each object, so the caller's is a copy.
        Key *copy = new_key(key->alg, key->flags, key->data, key->size);
        capi_drop(key);
        key = copy;
        if (!key) return capi_done(8, p, NULL, NULL);
    }
    capi_drop(p);
    return capi_publish(key, h, out);
}

int WIN(CryptGenKey, 16) CryptGenKey(uintptr_t h, u32 alg, u32 flags, uintptr_t *out) {
    if (!out) return capi_error(CAPI_PARAMETER);
    *out = 0;
    Provider *p = capi_get(h, PROVIDER);
    if (!p) return capi_error(CAPI_HANDLE);
    if (alg == 1 || alg == 2) alg = alg == 1 ? RSA_KEYX : RSA_SIGN;
    u32 bits = flags >> 16;
    if (alg == RSA_KEYX || alg == RSA_SIGN) {
        if (!bits) bits = 2048;
        if (flags & 0xbffeu) return capi_done(NTE_FLAGS, p, NULL, NULL); // CRYPT_ARCHIVABLE is allowed
        if (bits < 512 || bits > 4096 || bits % 16) return capi_done(NTE_FLAGS, p, NULL, NULL);
        return publish_key(p, generate_rsa(alg, bits, flags & EXPORTABLE), h, out);
    }
    u32 size = cipher_bytes(alg);
    if (!size || !capi_offers(p, alg)) return capi_done(NTE_ALGID, p, NULL, NULL);
    if ((flags & 0xfffeu) || (bits && bits != size * 8)) return capi_done(NTE_FLAGS, p, NULL, NULL);
    Key *key = new_key(alg, flags & EXPORTABLE, NULL, size);
    if (key && !SystemFunction036(key->data, size)) return capi_done(31, key, p, NULL);
    return publish_key(p, key, h, out);
}

static u32 rsa_unwrap(const Key *key, u8 *block, u32 *length);
int WIN(CryptImportKey, 24)
CryptImportKey(uintptr_t h, const u8 *blob, u32 length, uintptr_t wrapping, u32 flags, uintptr_t *out) {
    if (!out) return capi_error(CAPI_PARAMETER);
    *out = 0;
    if (!blob || length < 12) return capi_error(NTE_DATA);
    // CRYPT_OAEP, CRYPT_NO_SALT and CRYPT_IPSEC_HMAC_KEY
    if (flags & ~(EXPORTABLE | 0x10u | 0x40u | 0x100u)) return capi_error(NTE_FLAGS);
    Provider *p = capi_get(h, PROVIDER);
    if (!p) return capi_error(CAPI_HANDLE);
    u32 kind = blob_word(blob), alg = blob_word(blob + 4), error = NTE_TYPE;
    Key *key = NULL;
    if (kind == 0x0206 || kind == 0x0207) {
        if (wrapping) error = NTE_TYPE;
        else if ((alg != RSA_KEYX && alg != RSA_SIGN) || !valid_rsa(blob, length)) error = NTE_DATA;
        else {
            key = new_key(alg, kind == 0x0206 ? EXPORTABLE : flags & EXPORTABLE, blob, length);
            error = 0;
        }
    } else if (kind == 0x0208 && !wrapping) {
        u32 size = blob_word(blob + 8);
        int hmac = alg == ALG_RC2 && (flags & 0x100);
        if (size != length - 12 || (!hmac && size != cipher_bytes(alg))) error = NTE_DATA;
        else if (!hmac && !capi_offers(p, alg)) error = NTE_ALGID;
        else {
            key = new_key(alg, flags & EXPORTABLE, blob + 12, size);
            error = 0;
        }
    } else if (kind == 0x0201) {
        // A session key for the holder of the private key
        Key *pair = wrapping ? capi_get(wrapping, KEY) : NULL;
        u8 block[512];
        if (!pair) {
            lock();
            if ((pair = p->user[0])) __atomic_add_fetch(&pair->o.refs, 1, __ATOMIC_RELAXED);
            unlock();
        }
        u32 n = pair && is_private(pair) ? key_bytes(pair) : 0, size = n;
        if (!n) error = NTE_NO_KEY;
        else if (length != 12 + n || flags & 0x40) error = NTE_DATA;
        else {
            reverse_bytes(block, blob + 12, n);
            error = rsa_unwrap(pair, block, &size);
            if (!error && size != cipher_bytes(alg)) error = NTE_DATA;
            if (!error) {
                key = new_key(alg, flags & EXPORTABLE, NULL, size);
                if (key) reverse_bytes(key->data, block, size);
            }
            wipe(block, sizeof block);
        }
        capi_drop(pair);
    }
    if (error) return capi_done(error, p, NULL, NULL);
    return publish_key(p, key, h, out);
}

int WIN(CryptDestroyKey, 4) CryptDestroyKey(uintptr_t h) { return capi_close(h, KEY); }
int WIN(CryptDuplicateKey, 16) CryptDuplicateKey(uintptr_t h, u32 *reserved, u32 flags, uintptr_t *out) {
    if (reserved || flags || !out) return capi_error(CAPI_PARAMETER);
    Key *key = capi_get(h, KEY);
    if (!key) return capi_error(CAPI_HANDLE);
    Key *copy = new_key(key->alg, key->flags, key->data, key->size);
    if (!copy) return capi_done(8, key, NULL, NULL);
    copy->mode = key->mode;
    memcpy(copy->start, key->start, 16);
    memcpy(copy->chain, key->chain, 16);
    uintptr_t provider = key->o.provider;
    capi_drop(key);
    return capi_publish(copy, provider, out);
}
int WIN(CryptGetUserKey, 12) CryptGetUserKey(uintptr_t h, u32 spec, uintptr_t *out) {
    if (!out) return capi_error(CAPI_PARAMETER);
    *out = 0;
    Provider *p = capi_get(h, PROVIDER);
    if (!p) return capi_error(CAPI_HANDLE);
    Key *key = NULL, *copy = NULL;
    if (spec == 1 || spec == 2) {
        lock();
        if ((key = p->user[spec - 1])) __atomic_add_fetch(&key->o.refs, 1, __ATOMIC_RELAXED);
        unlock();
    }
    if (!key) return capi_done(NTE_NO_KEY, p, NULL, NULL);
    copy = new_key(key->alg, key->flags, key->data, key->size);
    if (!copy) return capi_done(8, p, key, NULL);
    capi_done(0, p, key, NULL);
    return capi_publish(copy, h, out);
}

// PKCS #1 type 2 block for encryption, big-endian and random filled.
static int rsa_wrap(const Key *pub, const u8 *data, u32 length, u8 *block) {
    u32 n = key_bytes(pub);
    if (length + 11 > n) return 0;
    u32 padding = n - length - 3;
    block[0] = 0;
    block[1] = 2;
    if (!SystemFunction036(block + 2, padding)) return 0;
    for (u32 i = 2; i < padding + 2; i++)
        while (!block[i])
            if (!SystemFunction036(block + i, 1)) return 0;
    block[padding + 2] = 0;
    memcpy(block + padding + 3, data, length);
    return rsa_public(pub, block);
}
static u32 rsa_unwrap(const Key *key, u8 *block, u32 *length) {
    u32 n = key_bytes(key), i = 2;
    if (!rsa_private(key, block)) return NTE_DATA;
    while (i < n && block[i]) ++i;
    if (block[0] || block[1] != 2 || i < 10 || i == n) return NTE_DATA;
    *length = n - ++i;
    for (u32 k = 0; k < *length; ++k) block[k] = block[i + k];
    return 0;
}

int WIN(CryptExportKey, 24)
CryptExportKey(uintptr_t h, uintptr_t wrapping, u32 blob, u32 flags, u8 *out, u32 *count) {
    if (!count) return capi_error(CAPI_PARAMETER);
    if (flags) return capi_error(NTE_FLAGS);
    Key *key = capi_get(h, KEY), *pub = wrapping ? capi_get(wrapping, KEY) : NULL;
    if (!key) return capi_done(CAPI_HANDLE, pub, NULL, NULL);
    u32 error = 0, size = 0;
    if (is_rsa(key)) {
        size = blob == 7 ? key->size : 20 + key_bytes(key);
        if ((blob != 6 && blob != 7) || wrapping) error = NTE_TYPE;
        else if (blob == 7 && !is_private(key)) error = NTE_KEY;
        else if (blob == 7 && !(key->flags & EXPORTABLE)) error = NTE_KEY_STATE;
    } else if (!(key->flags & EXPORTABLE)) error = NTE_KEY_STATE;
    else if (blob == 8 && !wrapping) size = 12 + key->size;
    else if (blob == 1) {
        if (!pub || pub->alg != RSA_KEYX || pub->o.provider != key->o.provider) error = NTE_KEY;
        else size = 12 + key_bytes(pub);
    } else error = NTE_TYPE;
    u32 room = out ? *count : 0;
    if (!error) {
        *count = size;
        if (out && room < size) error = CAPI_MORE;
    }
    if (error || !out) return capi_done(error, key, pub, NULL);
    if (blob == 6) {
        u32 header[3] = {0x0206, key->alg, 0x31415352};
        memcpy(out, key->data, size);
        memcpy(out, header, sizeof header);
    } else if (blob == 7) memcpy(out, key->data, size);
    else if (blob == 8) {
        u32 header[3] = {0x0208, key->alg, key->size};
        memcpy(out, header, sizeof header);
        memcpy(out + 12, key->data, key->size);
    } else {
        u32 header[3] = {0x0201, key->alg, RSA_KEYX};
        u8 block[512], value[32];
        reverse_bytes(value, key->data, key->size);
        if (!rsa_wrap(pub, value, key->size, block)) error = 31;
        else {
            memcpy(out, header, sizeof header);
            reverse_bytes(out + 12, block, size - 12);
        }
        wipe(value, sizeof value);
        wipe(block, sizeof block);
    }
    return capi_done(error, key, pub, NULL);
}

int WIN(CryptGetKeyParam, 20) CryptGetKeyParam(uintptr_t h, u32 param, u8 *data, u32 *bytes, u32 flags) {
    if (!bytes) return capi_error(CAPI_PARAMETER);
    if (flags) return capi_error(NTE_FLAGS);
    Key *key = capi_get(h, KEY);
    if (!key) return capi_error(CAPI_HANDLE);
    u32 block = cipher_block(key->alg), value = 0, error = 0;
    if (param == 7) value = key->alg;                                     // KP_ALGID
    else if (param == 9) value = is_rsa(key) ? 8 * key_bytes(key)         // KP_KEYLEN, without parity bits
                               : key->alg == ALG_DES ? 56 : key->alg == ALG_3DES ? 168 : 8 * key->size;
    else if (param == 8) value = is_rsa(key) ? 8 * key_bytes(key) : 8 * block; // KP_BLOCKLEN
    else if (param == 6) value = 0x3b | (key->flags & EXPORTABLE ? 4 : 0);     // KP_PERMISSIONS
    else if (block && param == 4) value = key->mode;                      // KP_MODE
    else if (block && param == 3) value = 1;                              // KP_PADDING
    else if (block && param == 1) return capi_done(capi_copy(data, bytes, key->start, block), key, NULL, NULL);
    else error = NTE_TYPE;
    if (!error) error = capi_copy(data, bytes, &value, 4);
    return capi_done(error, key, NULL, NULL);
}
int WIN(CryptSetKeyParam, 16) CryptSetKeyParam(uintptr_t h, u32 param, const u8 *data, u32 flags) {
    if (!data) return capi_error(CAPI_PARAMETER);
    if (flags) return capi_error(NTE_FLAGS);
    Key *key = capi_get(h, KEY);
    if (!key) return capi_error(CAPI_HANDLE);
    u32 block = cipher_block(key->alg), error = 0;
    if (!block) error = NTE_TYPE;
    else if (param == 1) {
        memcpy(key->start, data, block);
        memcpy(key->chain, data, block);
    } else if (param == 4) {
        u32 mode = blob_word(data);
        if (mode == 1 || mode == 2) key->mode = mode;
        else error = NTE_ALGID; // OFB, CFB and CTS
    } else if (param == 3) error = blob_word(data) == 1 ? 0 : NTE_FLAGS;
    else error = NTE_TYPE;
    return capi_done(error, key, NULL, NULL);
}

// Hashes
static const Digest *capi_digest(u32 alg) {
    switch (alg) {
    case ALG_MD5: return &digests[0];
    case ALG_SHA1: return &digests[1];
    case ALG_SHA256: return &digests[2];
    case ALG_SHA384: return &digests[3];
    case ALG_SHA512: return &digests[4];
    }
    return NULL;
}
int WIN(CryptCreateHash, 20) CryptCreateHash(uintptr_t h, u32 alg, uintptr_t key_handle, u32 flags, uintptr_t *out) {
    if (!out) return capi_error(CAPI_PARAMETER);
    *out = 0;
    if (flags) return capi_error(NTE_FLAGS);
    Provider *p = capi_get(h, PROVIDER);
    if (!p) return capi_error(CAPI_HANDLE);
    const Digest *digest = capi_digest(alg);
    if ((!digest && alg != ALG_HMAC && alg != ALG_SSL3) || !capi_offers(p, alg)) return capi_done(NTE_ALGID, p, NULL, NULL);
    Key *key = NULL;
    if (alg == ALG_HMAC) key = capi_get(key_handle, KEY);
    if ((alg == ALG_HMAC) != (key && !is_rsa(key)) || (alg != ALG_HMAC && key_handle)) return capi_done(NTE_KEY, p, key, NULL);
    LegacyHash *hash = capi_new(HASH, sizeof *hash);
    if (!hash) return capi_done(8, p, key, NULL);
    hash->alg = alg;
    if (digest) {
        hash->size = digest->size;
        state_init(&hash->state, digest, 0, NULL, 0);
    } else if (alg == ALG_SSL3) hash->size = 36;
    else {
        // The digest follows with HP_HMAC_INFO. Longer keys need it as well.
        if (key->size > sizeof hash->key) return capi_done(NTE_LEN, p, key, hash);
        hash->key_size = key->size;
        memcpy(hash->key, key->data, key->size);
    }
    capi_done(0, p, key, NULL);
    return capi_publish(hash, h, out);
}
int WIN(CryptDestroyHash, 4) CryptDestroyHash(uintptr_t h) { return capi_close(h, HASH); }
int WIN(CryptDuplicateHash, 16) CryptDuplicateHash(uintptr_t h, u32 *reserved, u32 flags, uintptr_t *out) {
    if (reserved || flags || !out) return capi_error(CAPI_PARAMETER);
    LegacyHash *hash = capi_get(h, HASH);
    if (!hash) return capi_error(CAPI_HANDLE);
    LegacyHash *copy = capi_new(HASH, sizeof *copy);
    if (!copy) return capi_done(8, hash, NULL, NULL);
    memcpy(&copy->alg, &hash->alg, sizeof *copy - offsetof(LegacyHash, alg));
    uintptr_t provider = hash->o.provider;
    capi_drop(hash);
    return capi_publish(copy, provider, out);
}
static u32 hash_data(LegacyHash *hash, const void *data, u32 size) {
    if (hash->done || !hash->state.digest) return NTE_HASH_STATE;
    state_update(&hash->state, data, size);
    return 0;
}
int WIN(CryptHashData, 16) CryptHashData(uintptr_t h, const void *data, u32 size, u32 flags) {
    if (flags) return capi_error(NTE_FLAGS);
    if (!data && size) return capi_error(CAPI_PARAMETER);
    LegacyHash *hash = capi_get(h, HASH);
    return capi_done(hash ? hash_data(hash, data, size) : CAPI_HANDLE, hash, NULL, NULL);
}
int WIN(CryptHashSessionKey, 12) CryptHashSessionKey(uintptr_t h, uintptr_t key_handle, u32 flags) {
    if (flags & ~1u) return capi_error(NTE_FLAGS);
    LegacyHash *hash = capi_get(h, HASH);
    Key *key = capi_get(key_handle, KEY);
    u32 error = !hash || !key ? CAPI_HANDLE : is_rsa(key) ? NTE_KEY : hash_data(hash, key->data, key->size);
    return capi_done(error, hash, key, NULL);
}
static u32 hash_finish(LegacyHash *hash) {
    if (hash->done) return 0;
    if (!hash->state.digest) return NTE_HASH_STATE;
    state_finish(&hash->state, hash->value);
    hash->done = 1;
    return 0;
}
int WIN(CryptGetHashParam, 20) CryptGetHashParam(uintptr_t h, u32 param, void *out, u32 *length, u32 flags) {
    if (!length) return capi_error(CAPI_PARAMETER);
    if (flags) return capi_error(NTE_FLAGS);
    if (param != 1 && param != 2 && param != 4) return capi_error(NTE_TYPE);
    LegacyHash *hash = capi_get(h, HASH);
    if (!hash) return capi_error(CAPI_HANDLE);
    u32 error = 0, value = param == 1 ? hash->alg : hash->size;
    // Reading the value ends the hash, asking for its size does not.
    if (param == 2 && out && *length >= hash->size) error = hash_finish(hash);
    if (!error) error = param == 2 ? capi_copy(out, length, hash->value, hash->size) : capi_copy(out, length, &value, 4);
    return capi_done(error, hash, NULL, NULL);
}
int WIN(CryptSetHashParam, 16) CryptSetHashParam(uintptr_t h, u32 param, const u8 *data, u32 flags) {
    struct HmacInfo { u32 alg; const u8 *inner; u32 inner_size; const u8 *outer; u32 outer_size; };
    if (!data) return capi_error(CAPI_PARAMETER);
    if (flags) return capi_error(NTE_FLAGS);
    LegacyHash *hash = capi_get(h, HASH);
    if (!hash) return capi_error(CAPI_HANDLE);
    u32 error = 0;
    if (param == 2 && hash->size) { // HP_HASHVAL
        memcpy(hash->value, data, hash->size);
        hash->done = 1;
    } else if (param == 5 && hash->alg == ALG_HMAC) { // HP_HMAC_INFO
        const struct HmacInfo *info = (const void *)data;
        const Digest *digest = capi_digest(info->alg);
        if (!digest) error = NTE_ALGID;
        else if (info->inner_size || info->outer_size) error = NTE_DATA; // only the standard padding
        else {
            hash->size = digest->size;
            state_init(&hash->state, digest, 1, hash->key, hash->key_size);
        }
    } else error = NTE_TYPE;
    return capi_done(error, hash, NULL, NULL);
}

int WIN(CryptDeriveKey, 20) CryptDeriveKey(uintptr_t h, u32 alg, uintptr_t base, u32 flags, uintptr_t *out) {
    if (!out) return capi_error(CAPI_PARAMETER);
    *out = 0;
    Provider *p = capi_get(h, PROVIDER);
    LegacyHash *hash = capi_get(base, HASH);
    u32 size = cipher_bytes(alg), error = 0;
    if (!p || !hash) error = CAPI_HANDLE;
    else if (!size || !capi_offers(p, alg)) error = NTE_ALGID;
    else if (flags >> 16 && flags >> 16 != size * 8) error = NTE_FLAGS;
    else if (hash->alg == ALG_HMAC || hash->alg == ALG_SSL3) error = NTE_HASH;
    else error = hash_finish(hash);
    if (error) return capi_done(error, p, hash, NULL);
    // A hash that is too short, and every hash for AES of an older kind, is
    // stretched as documented: two hashes over 0x36 and 0x5c pads.
    u8 bytes[128];
    memcpy(bytes, hash->value, hash->size);
    if (hash->size < size || (alg >= AES_128 && hash->alg < ALG_SHA256)) {
        State state;
        for (u32 half = 0; half < 2; ++half) {
            u8 pad[64];
            for (u32 i = 0; i < 64; ++i) pad[i] = (half ? 0x5c : 0x36) ^ (i < hash->size ? hash->value[i] : 0);
            state_init(&state, capi_digest(hash->alg), 0, NULL, 0);
            state_update(&state, pad, 64);
            state_finish(&state, bytes + half * hash->size);
            wipe(pad, sizeof pad);
        }
        wipe(&state, sizeof state);
    }
    Key *key = new_key(alg, flags & EXPORTABLE, bytes, size);
    wipe(bytes, sizeof bytes);
    capi_drop(hash);
    return publish_key(p, key, h, out);
}

// PKCS #1 signatures: 00 01 FF.. 00, the digest's identifier, the digest
static u32 signature_block(const LegacyHash *hash, u32 flags, u8 *block, u32 n) {
    static const u8 md5[] = {0x30, 0x20, 0x30, 0x0c, 6, 8, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 2, 5, 5, 0, 4, 0x10};
    static const u8 sha1[] = {0x30, 0x21, 0x30, 9, 6, 5, 0x2b, 0x0e, 3, 2, 0x1a, 5, 0, 4, 0x14};
    u8 sha2[] = {0x30, 0x31, 0x30, 0x0d, 6, 9, 0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, 1, 5, 0, 4, 0x20};
    const u8 *prefix = NULL;
    u32 length = 0;
    if (flags & ~1u) return NTE_FLAGS;
    if (hash->alg == ALG_HMAC) return NTE_HASH;
    if (!(flags & 1)) { // CRYPT_NOHASHOID
        if (hash->alg == ALG_MD5) prefix = md5, length = sizeof md5;
        else if (hash->alg == ALG_SHA1) prefix = sha1, length = sizeof sha1;
        else if (hash->alg != ALG_SSL3) {
            sha2[1] = 0x11 + hash->size;
            sha2[14] = 1 + (hash->alg - ALG_SHA256);
            sha2[18] = hash->size;
            prefix = sha2, length = sizeof sha2;
        }
    }
    if (n < length + hash->size + 11) return NTE_LEN;
    u32 at = n - length - hash->size;
    memset(block, 0xff, n);
    block[0] = 0;
    block[1] = 1;
    block[at - 1] = 0;
    if (length) memcpy(block + at, prefix, length);
    memcpy(block + at + length, hash->value, hash->size);
    return 0;
}
static int sign_hash(uintptr_t h, u32 spec, const void *description, u32 flags, u8 *out, u32 *count) {
    if (!count || description) return capi_error(CAPI_PARAMETER);
    LegacyHash *hash = capi_get(h, HASH);
    Provider *p = hash ? capi_get(hash->o.provider, PROVIDER) : NULL;
    if (!p) return capi_done(CAPI_HANDLE, hash, NULL, NULL);
    Key *key = NULL;
    lock();
    if ((spec == 1 || spec == 2) && (key = p->user[spec - 1])) __atomic_add_fetch(&key->o.refs, 1, __ATOMIC_RELAXED);
    unlock();
    if (!key) return capi_done(NTE_NO_KEY, hash, p, NULL);
    u8 block[512], reversed[512];
    u32 n = key_bytes(key), error = 0;
    if (out && *count >= n) {
        error = hash_finish(hash);
        if (!error) error = signature_block(hash, flags, block, n);
        if (!error && !rsa_private(key, block)) error = NTE_FAIL;
        if (!error) reverse_bytes(reversed, block, n);
    }
    if (!error) error = capi_copy(out, count, reversed, n);
    return capi_done(error, hash, p, key);
}
int WIN(CryptSignHashW, 24) CryptSignHashW(uintptr_t h, u32 spec, const u16 *text, u32 flags, u8 *out, u32 *count) {
    return sign_hash(h, spec, text, flags, out, count);
}
int WIN(CryptSignHashA, 24) CryptSignHashA(uintptr_t h, u32 spec, const char *text, u32 flags, u8 *out, u32 *count) {
    return sign_hash(h, spec, text, flags, out, count);
}
static int verify_hash(uintptr_t h, const u8 *signature, u32 size, uintptr_t pub, const void *description, u32 flags) {
    if (!signature || description) return capi_error(CAPI_PARAMETER);
    LegacyHash *hash = capi_get(h, HASH);
    Key *key = capi_get(pub, KEY);
    if (!hash || !key) return capi_done(CAPI_HANDLE, hash, key, NULL);
    if (!is_rsa(key)) return capi_done(NTE_KEY, hash, key, NULL);
    u8 expected[512], block[512], different = 0;
    u32 n = key_bytes(key), error = hash_finish(hash);
    if (!error && size != n) error = NTE_SIGNATURE;
    if (!error) error = signature_block(hash, flags, expected, n);
    if (!error) {
        reverse_bytes(block, signature, n);
        if (!rsa_public(key, block)) error = NTE_SIGNATURE;
        for (u32 i = 0; !error && i < n; ++i) different |= block[i] ^ expected[i];
        if (different) error = NTE_SIGNATURE;
    }
    return capi_done(error, hash, key, NULL);
}
int WIN(CryptVerifySignatureW, 24)
CryptVerifySignatureW(uintptr_t h, const u8 *signature, u32 size, uintptr_t pub, const u16 *text, u32 flags) {
    return verify_hash(h, signature, size, pub, text, flags);
}
int WIN(CryptVerifySignatureA, 24)
CryptVerifySignatureA(uintptr_t h, const u8 *signature, u32 size, uintptr_t pub, const char *text, u32 flags) {
    return verify_hash(h, signature, size, pub, text, flags);
}

// Block ciphers. ECB is CBC with an empty chain for every block.
static void cipher_run(Key *key, u8 *data, u32 size, int encrypt) {
    union {
        br_aes_ct_cbcenc_keys aes_enc;
        br_aes_ct_cbcdec_keys aes_dec;
        br_des_ct_cbcenc_keys des_enc;
        br_des_ct_cbcdec_keys des_dec;
    } c;
    u32 block = cipher_block(key->alg), step = key->mode == 2 ? block : size;
    if (block == 16) {
        if (encrypt) br_aes_ct_cbcenc_init(&c.aes_enc, key->data, key->size);
        else br_aes_ct_cbcdec_init(&c.aes_dec, key->data, key->size);
    } else if (encrypt) br_des_ct_cbcenc_init(&c.des_enc, key->data, key->size);
    else br_des_ct_cbcdec_init(&c.des_dec, key->data, key->size);
    for (u32 at = 0; at < size; at += step) {
        if (key->mode == 2) memset(key->chain, 0, 16);
        if (block == 16) {
            if (encrypt) br_aes_ct_cbcenc_run(&c.aes_enc, key->chain, data + at, step);
            else br_aes_ct_cbcdec_run(&c.aes_dec, key->chain, data + at, step);
        } else if (encrypt) br_des_ct_cbcenc_run(&c.des_enc, key->chain, data + at, step);
        else br_des_ct_cbcdec_run(&c.des_dec, key->chain, data + at, step);
    }
    wipe(&c, sizeof c);
}

int WIN(CryptEncrypt, 28)
CryptEncrypt(uintptr_t h, uintptr_t hash_handle, int final, u32 flags, u8 *data, u32 *bytes, u32 room) {
    if (!bytes) return capi_error(CAPI_PARAMETER);
    if (flags & ~0x40u) return capi_error(NTE_FLAGS);
    Key *key = capi_get(h, KEY);
    LegacyHash *hash = hash_handle ? capi_get(hash_handle, HASH) : NULL;
    if (!key || (hash_handle && !hash)) return capi_done(!key ? CAPI_HANDLE : NTE_HASH, key, hash, NULL);
    u32 length = *bytes, error = 0, block = cipher_block(key->alg), total;
    if (is_rsa(key)) {
        u8 text[512];
        total = key_bytes(key);
        *bytes = total;
        if (key->alg != RSA_KEYX) error = NTE_KEY;
        else if (!data) error = 0;
        else if (length + (flags & 0x40 ? 42 : 11) > total) error = NTE_LEN;
        else if (room < total) error = CAPI_MORE;
        else {
            if (hash) error = hash_data(hash, data, length);
            if (error) ;
            else if (flags & 0x40) {
                const br_prng_class *rng = &system_rng_class;
                u8 modulus[512], exponent[4];
                reverse_bytes(modulus, key->data + 20, total);
                reverse_bytes(exponent, key->data + 16, 4);
                br_rsa_public_key rsa = {modulus, total, exponent, sizeof exponent};
                if (br_rsa_i31_oaep_encrypt(&rng, &br_sha1_vtable, NULL, 0, &rsa, text, sizeof text, data, length) != total)
                    error = NTE_FAIL;
            } else if (!rsa_wrap(key, data, length, text)) error = NTE_FAIL;
            if (!error) reverse_bytes(data, text, total);
        }
        return capi_done(error, key, hash, NULL);
    }
    if (!block) return capi_done(NTE_KEY, key, hash, NULL);
    total = final ? (length / block + 1) * block : length;
    if (!final && length % block) error = NTE_DATA;
    else {
        *bytes = total;
        if (data && room < total) error = CAPI_MORE;
    }
    if (!error && data) {
        if (hash) error = hash_data(hash, data, length);
        if (!error) {
            if (final) memset(data + length, (int)(total - length), total - length);
            cipher_run(key, data, total, 1);
            if (final) memcpy(key->chain, key->start, 16);
        }
    }
    return capi_done(error, key, hash, NULL);
}

int WIN(CryptDecrypt, 24) CryptDecrypt(uintptr_t h, uintptr_t hash_handle, int final, u32 flags, u8 *data, u32 *bytes) {
    if (!bytes || !data) return capi_error(CAPI_PARAMETER);
    if (flags & ~0x40u) return capi_error(NTE_FLAGS);
    Key *key = capi_get(h, KEY);
    LegacyHash *hash = hash_handle ? capi_get(hash_handle, HASH) : NULL;
    if (!key || (hash_handle && !hash)) return capi_done(!key ? CAPI_HANDLE : NTE_HASH, key, hash, NULL);
    u32 length = *bytes, error = 0, block = cipher_block(key->alg);
    if (is_rsa(key)) {
        u8 text[512];
        u32 n = key_bytes(key), size = n;
        if (!is_private(key) || key->alg != RSA_KEYX) error = NTE_KEY;
        else if (length != n) error = NTE_LEN;
        else {
            reverse_bytes(text, data, n);
            if (flags & 0x40) {
                u8 part[5][256];
                size_t out = n;
                u32 half = n / 2;
                for (u32 i = 0; i < 5; ++i) reverse_bytes(part[i], key->data + 20 + n + i * half, half);
                br_rsa_private_key rsa = {8 * n, part[0], half, part[1], half, part[2], half, part[3], half, part[4], half};
                if (!br_rsa_i31_oaep_decrypt(&br_sha1_vtable, NULL, 0, &rsa, text, &out)) error = NTE_DATA;
                size = (u32)out;
                wipe(part, sizeof part);
            } else error = rsa_unwrap(key, text, &size);
            if (!error) {
                memcpy(data, text, size);
                *bytes = size;
                if (hash) error = hash_data(hash, data, size);
            }
            wipe(text, sizeof text);
        }
        return capi_done(error, key, hash, NULL);
    }
    if (!block) return capi_done(NTE_KEY, key, hash, NULL);
    if (length % block || (final && !length)) return capi_done(NTE_DATA, key, hash, NULL);
    cipher_run(key, data, length, 0);
    if (final) {
        memcpy(key->chain, key->start, 16);
        u32 pad = data[length - 1];
        if (!pad || pad > block) error = NTE_DATA;
        for (u32 i = 1; !error && i <= pad; ++i)
            if (data[length - i] != pad) error = NTE_DATA;
        if (!error) *bytes = length -= pad;
    }
    if (!error && hash) error = hash_data(hash, data, length);
    return capi_done(error, key, hash, NULL);
}
