// SPDX-License-Identifier: MIT
// WinVerifyTrust for file-based Authenticode. No UI, catalog lookup or
// provider callbacks. A result other than zero is always a failed check.
#include "wintrust.h"
#include <bearssl.h>

extern int __stdcall SystemTimeToFileTime(const u16 *, int64_t *);
extern void *memset(void *, int, size_t);
extern void *memcpy(void *, const void *, size_t);

extern int __stdcall ReadFile(u32, void *, u32, u32 *, void *);
extern u32 __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, u32);
extern int __stdcall GetFileSizeEx(u32, int64_t *);
extern int __stdcall CloseHandle(u32);
extern int memcmp(const void *, const void *, size_t);
extern void *malloc(size_t);
extern void free(void *);
extern void __stdcall GetSystemTime(u16 *);

typedef struct {
    u32 size;
    const u16 *path;
    u32 file, subject;
} FileInfo;
typedef struct {
    u32 size, policy, sip, ui, revocation, choice;
    const FileInfo *file;
    u32 action, state, url, flags, context, settings;
} Trust;
_Static_assert(sizeof(Trust) == 52 && sizeof(FileInfo) == 16, "WINTRUST_DATA32");

static const u32 generic_v2[] = {0x00aac56b, 0x11d0cd44, 0xc000c28c, 0xee95c24f};

typedef struct {
    u32 size;
    const WxeCertContext *cert;
    u32 errors, info, revocation, issuance, application, message;
} Element;

typedef struct {
    u32 size, errors, info, count;
    const Element **elements;
    u32 trust_list, freshness, age;
} Simple;

typedef struct {
    u32 size, errors, info, count;
    const Simple **chains;
    u32 lower_count, lower, freshness, age, flags, guid[4];
} Chain;

typedef struct {
    u32 size;
    const WxeCertContext *cert;
    u32 commercial, trusted_root, self_signed, test, reason, confidence, error;
    u32 trust_list, list_signer, ctl, ctl_error, cyclic;
    const Element *element;
} ProviderCert;

typedef struct {
    u32 size;
    WxeFileTime at;
    u32 count;
    const ProviderCert *certs;
    u32 type;
    const void *signer;
    u32 error, counters, counter_signers;
    const Chain *chain;
} ProviderSigner;

typedef struct {
    u32 size;
    const Trust *data;
    u32 opened, window;
    const u32 *action;
    u32 provider, error, security, policy, functions, steps, step_errors, stores, store_list;
    u32 encoding, message, count;
    const ProviderSigner *signers;
    u32 private_count, private_data, choice, sip, usage, recall;
    WxeFileTime now;
    u32 ctl_usage, flags, final_error, request, settings, ui, signature, options;
} Provider;
_Static_assert(sizeof(Element) == 32 && sizeof(Simple) == 32 && sizeof(Chain) == 56, "CERT_CHAIN_CONTEXT32");
_Static_assert(sizeof(ProviderCert) == 60 && sizeof(ProviderSigner) == 44 &&
               sizeof(Provider) == 136, "CRYPT_PROVIDER_DATA32");

// Public views borrow the verification state's lifetime. Retain a digest
// outside the returned allocation to detect edits to the verified chain.
typedef struct {
    Provider provider;
    ProviderSigner signer;
    ProviderCert certs[3];
    Chain chain;
    const Simple *first;
    Simple simple;
    const Element *list[3];
    Element elements[3];
    WxeCertContext contexts[3];
    u8 records[];
} View;

enum { MAX_STATES = 16 };
typedef struct {
    u32 handle, size;
    View *view;
    u8 digest[32];
} State;
static State states[MAX_STATES];
static u32 generation;
static unsigned char busy;

static void lock(void) {
    while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void unlock(void) { __atomic_clear(&busy, __ATOMIC_RELEASE); }

static void view_hash(const State *state, u8 digest[32]) {
    br_sha256_context ctx;
    br_sha256_init(&ctx);
    br_sha256_update(&ctx, state->view, state->size);
    br_sha256_out(&ctx, digest);
}

int wxe_auth_time(AuthTime at, WxeFileTime *out) {
    u16 t[8] = {at.date / 10000, at.date / 100 % 100, 0, at.date % 100,
                at.clock / 10000, at.clock / 100 % 100, at.clock % 100, 0};
    int64_t value;
    if (!SystemTimeToFileTime(t, &value))
        return 0;
    *out = (WxeFileTime){(u32)value, (u32)(value >> 32)};
    return 1;
}

static int record(void *context, const AuthCertificate *const chain[3],
                  const Signer *signer, AuthTime at) {
    State *state = context;
    u32 size = wxe_auth_records(chain, signer, NULL, NULL);
    if (!size || size > 2 * 1024 * 1024)
        return 0;
    state->size = sizeof(View) + size;
    View *v = malloc(state->size);
    if (!v)
        return 0;
    memset(v, 0, state->size);
    if (wxe_auth_records(chain, signer, v->contexts, v->records) != size ||
        !wxe_auth_time(at, &v->signer.at)) {
        free(v);
        return 0;
    }
    v->provider.size = sizeof(Provider);
    v->provider.action = generic_v2;
    v->provider.encoding = 0x10001;
    v->provider.count = 1;
    v->provider.signers = &v->signer;
    v->provider.flags = 0x00040000; // CPD_REVOCATION_CHECK_CHAIN
    v->signer.size = sizeof(ProviderSigner);
    v->signer.count = 3;
    v->signer.certs = v->certs;
    v->signer.signer = v->records;
    v->signer.chain = &v->chain;
    v->chain.size = sizeof(Chain);
    v->chain.count = 1;
    v->chain.chains = &v->first;
    v->first = &v->simple;
    v->simple.size = sizeof(Simple);
    v->simple.count = 3;
    v->simple.elements = v->list;
    for (u32 i = 0; i < 3; i++) {
        v->list[i] = &v->elements[i];
        v->elements[i].size = sizeof(Element);
        v->elements[i].cert = &v->contexts[i];
        v->certs[i].size = sizeof(ProviderCert);
        v->certs[i].cert = &v->contexts[i];
        v->certs[i].element = v->list[i];
        v->certs[i].trusted_root = v->certs[i].self_signed = i == 2;
        v->certs[i].confidence = 0x11000000; // CERT_CONFIDENCE_SIG | CERT_CONFIDENCE_TIME
    }
    state->view = v;
    return 1;
}

static u32 publish(State state, Trust *data, u32 window, AuthTime now) {
    View *view = state.view;
    if (!view || !wxe_auth_time(now, &view->provider.now)) {
        free(view);
        return AUTH_BAD_TIMESTAMP;
    }
    view->provider.data = data;
    view->provider.window = window;
    view_hash(&state, state.digest);
    lock();
    for (u32 i = 0; i < MAX_STATES; i++) {
        if (states[i].view)
            continue;
        state.handle = 0x40000000u | ((++generation & 0x00ffffffu) << 4) | i;
        states[i] = state;
        unlock();
        data->state = state.handle;
        return 0;
    }
    unlock();
    free(view);
    return AUTH_NO_MEMORY;
}

static u32 release(Trust *data) {
    if (!data->state)
        return 0;
    lock();
    State *slot = &states[data->state & (MAX_STATES - 1)];
    if (!slot->view || slot->handle != data->state) {
        unlock();
        return 0x80070006;
    }
    View *view = slot->view;
    *slot = (State){0};
    unlock();
    data->state = 0;
    free(view);
    return 0;
}

const Provider *WIN(WTHelperProvDataFromStateData, 4) WTHelperProvDataFromStateData(u32 handle) {
    lock();
    const State *slot = &states[handle & (MAX_STATES - 1)];
    const Provider *result = slot->view && slot->handle == handle ? &slot->view->provider : NULL;
    unlock();
    return result;
}

const ProviderSigner *WIN(WTHelperGetProvSignerFromChain, 16)
    WTHelperGetProvSignerFromChain(const Provider *provider, u32 index, int counter, u32 counter_index) {
    if (!provider || index || counter || counter_index)
        return NULL;
    const ProviderSigner *result = NULL;
    lock();
    for (u32 i = 0; i < MAX_STATES; i++) {
        View *v = states[i].view;
        if (v && provider == &v->provider) {
            result = &v->signer;
            break;
        }
    }
    unlock();
    return result;
}

typedef struct {
    u32 size, flags, extra;
} Policy;
typedef struct {
    u32 size, error, chain, element, extra;
} PolicyResult;

int WIN(CertVerifyCertificateChainPolicy, 16)
    CertVerifyCertificateChainPolicy(u32 policy, const Chain *chain, const Policy *params, PolicyResult *out) {
    if (!out || out->size != sizeof *out || out->extra || !chain ||
        (params && (params->size != sizeof *params || params->extra))) {
        SetLastError(87);
        return 0;
    }
    u32 flags = params ? params->flags : 0;
    // CERT_CHAIN_POLICY_MICROSOFT_ROOT. All states have been checked
    // against the separate pinned 2010 production root, never test roots.
    if (policy != 7 || (flags & ~0x70000u)) {
        SetLastError(50);
        return 0;
    }
    int valid = 0;
    lock();
    for (u32 i = 0; i < MAX_STATES; i++) {
        const State *state = &states[i];
        View *v = state->view;
        if (v && chain == &v->chain) {
            u8 digest[32];
            view_hash(state, digest);
            valid = !memcmp(state->digest, digest, sizeof digest);
            break;
        }
    }
    unlock();
    if (!valid) {
        SetLastError(6);
        return 0;
    }
    // CHECK_APPLICATION_ROOT asks for Microsoft Root CA 2011 instead.
    // The function result signals whether the policy could be evaluated.
    if (flags & 0x20000u)
        *out = (PolicyResult){sizeof *out, AUTH_UNTRUSTED_ROOT, 0, 2, 0};
    else
        *out = (PolicyResult){sizeof *out, 0, UINT32_MAX, UINT32_MAX, 0};
    return 1;
}

static int read_exact(void *file, void *target, u32 n) {
    for (u32 pos = 0; pos < n;) {
        u32 count;
        if (!ReadFile(U(file), (u8 *)target + pos, n - pos, &count, NULL) || !count || count > n - pos)
            return 0;
        pos += count;
    }
    return 1;
}

static Bytes load(const u16 *path, u32 max) {
    Bytes result = {0};
    u32 file = CreateFileW(path, 0x80000000u, 1, NULL, 3, 0, 0);
    if (file == UINT32_MAX)
        return result;
    int64_t n;
    if (GetFileSizeEx(file, &n) && n > 0 && n <= max) {
        u8 *bytes = malloc((u32)n);
        if (bytes && read_exact(PTR(file), bytes, (u32)n))
            result = (Bytes){bytes, (u32)n};
        else
            free(bytes);
    }
    CloseHandle(file);
    return result;
}

static void load_store(AuthStore *store) {
    // Independent verification of the full DER fingerprint and three
    // signed revocation lists is mandatory even for user-supplied files.
    store->root = load(L"C:\\Windows\\WXETrust\\msroot2010.crt", 16384);
    if (!store->root.n)
        return;
    store->root_crl = load(L"C:\\Windows\\WXETrust\\root.crl", 1024 * 1024);
    store->signing_crl = load(L"C:\\Windows\\WXETrust\\codesign.crl", 1024 * 1024);
    store->timestamp_crl = load(L"C:\\Windows\\WXETrust\\timestamp.crl", 1024 * 1024);
    u16 t[8] = {0};
    GetSystemTime(t);
    store->now.date = t[0] * 10000u + t[1] * 100u + t[3];
    store->now.clock = t[4] * 10000u + t[5] * 100u + t[6];
}

u32 WIN(WinVerifyTrust, 12) WinVerifyTrust(u32 window, const void *action, Trust *data) {
    if (!action || memcmp(action, generic_v2, sizeof generic_v2))
        return 0x800b0002; // TRUST_E_ACTION_UNKNOWN
    if (!data || (data->size != 48 && data->size != 52))
        return 0x80070057;
    if (data->action == 2) // WTD_STATEACTION_CLOSE
        return release(data);
    if (data->choice != 1 || data->action > 1 || data->state || data->policy || data->sip ||
        data->revocation > 1 || data->context > 1 || (data->flags & ~0x3040u) ||
        (data->size == 52 && data->settings))
        return AUTH_UNSUPPORTED;
    const FileInfo *info = data->file;
    if (!info || info->size != sizeof *info || !info->path || !*info->path)
        return 0x80070057;
    if (info->file || info->subject)
        return AUTH_UNSUPPORTED;
    u32 handle = CreateFileW(info->path, 0x80000000u, 1, NULL, 3, 0, 0);
    if (handle == UINT32_MAX)
        return AUTH_NOT_READABLE;
    int64_t size;
    u32 status = AUTH_NOT_READABLE;
    if (GetFileSizeEx(handle, &size) && size >= 0 && size <= UINT32_MAX) {
        AuthStore store = {0};
        State state = {0};
        load_store(&store);
        if (data->action == 1) {
            store.record = record;
            store.context = &state;
        }
        status = auth_file(PTR(handle), read_exact, (u32)size, &store);
        if (!status && store.record)
            status = publish(state, data, window, store.now);
        free((void *)store.root.p);
        free((void *)store.root_crl.p);
        free((void *)store.signing_crl.p);
        free((void *)store.timestamp_crl.p);
    }
    CloseHandle(handle);
    return status;
}
