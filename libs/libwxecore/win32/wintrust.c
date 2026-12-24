// SPDX-License-Identifier: MIT
// WinVerifyTrust for file-based Authenticode. No UI, catalog lookup or
// provider callbacks. A result other than zero is always a failed check.
#include "wintrust.h"
#include <bearssl.h>

extern int __stdcall SystemTimeToFileTime(const u16 *, int64_t *);
extern void *memset(void *, int, size_t);
extern void *memcpy(void *, const void *, size_t);

DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
DISPATCH_IMPORT int __stdcall SetFilePointerEx(uintptr_t, int64_t, int64_t *, u32);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
extern int memcmp(const void *, const void *, size_t);
extern void *malloc(size_t);
extern void free(void *);
extern void __stdcall GetSystemTime(u16 *);

typedef struct {
    u32 size;
    const u16 *path;
    uintptr_t file;
    const void *subject;
} FileInfo;
typedef struct {
    u32 size;
    const void *policy, *sip;
    u32 ui, revocation, choice;
    const FileInfo *file;
    u32 action;
    uintptr_t state;
    const u16 *url;
    u32 flags, context;
    const void *settings;
} Trust;
_Static_assert(sizeof(Trust) == (sizeof(void *) == 4 ? 52 : 88), "WINTRUST_DATA");
_Static_assert(sizeof(FileInfo) == 4 * sizeof(void *), "WINTRUST_FILE_INFO");

static const u32 generic_v2[] = {0x00aac56b, 0x11d0cd44, 0xc000c28c, 0xee95c24f};

typedef struct {
    u32 size;
    const WxeCertContext *cert;
    u32 errors, info;
    const void *revocation, *issuance, *application;
    const u16 *message;
} Element;

typedef struct {
    u32 size, errors, info, count;
    const Element **elements;
    const void *trust_list;
    u32 freshness, age;
} Simple;

typedef struct {
    u32 size, errors, info, count;
    const Simple **chains;
    u32 lower_count;
    const void *lower;
    u32 freshness, age, flags, guid[4];
} Chain;

typedef struct {
    u32 size;
    const WxeCertContext *cert;
    u32 commercial, trusted_root, self_signed, test, reason, confidence, error;
    const void *trust_list;
    u32 list_signer;
    const void *ctl;
    u32 ctl_error, cyclic;
    const Element *element;
} ProviderCert;

typedef struct {
    u32 size;
    WxeFileTime at;
    u32 count;
    const ProviderCert *certs;
    u32 type;
    const void *signer;
    u32 error, counters;
    const void *counter_signers;
    const Chain *chain;
} ProviderSigner;

typedef struct {
    u32 size;
    const Trust *data;
    u32 opened;
    uintptr_t window;
    const u32 *action;
    uintptr_t provider;
    u32 error, security, policy;
    const void *functions;
    u32 steps;
    const u32 *step_errors;
    u32 stores;
    const void *store_list;
    u32 encoding;
    uintptr_t message;
    u32 count;
    const ProviderSigner *signers;
    u32 private_count;
    const void *private_data;
    u32 choice;
    const void *sip;
    const char *usage;
    u32 recall;
    WxeFileTime now;
    const char *ctl_usage;
    u32 flags, final_error;
    const void *request;
    u32 settings, ui;
    const void *signature, *options;
} Provider;
#ifdef _M_IX86
_Static_assert(sizeof(Element) == 32 && sizeof(Simple) == 32 && sizeof(Chain) == 56, "CERT_CHAIN_CONTEXT32");
_Static_assert(sizeof(ProviderCert) == 60 && sizeof(ProviderSigner) == 44 &&
               sizeof(Provider) == 136, "CRYPT_PROVIDER_DATA32");
#else
_Static_assert(sizeof(Element) == 56 && sizeof(Simple) == 40 && sizeof(Chain) == 72, "CERT_CHAIN_CONTEXT64");
_Static_assert(sizeof(ProviderCert) == 88 && sizeof(ProviderSigner) == 64 &&
               sizeof(Provider) == 240, "CRYPT_PROVIDER_DATA64");
#endif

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
    uintptr_t handle;
    u32 size;
    View *view;
    u8 digest[32];
    int application_root;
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
                  const Signer *signer, AuthTime at, int application_root) {
    State *state = context;
    u32 size = wxe_auth_records(chain, signer, NULL, NULL);
    if (!size || size > 2 * 1024 * 1024)
        return 0;
    state->application_root = application_root;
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

static u32 publish(State state, Trust *data, uintptr_t window, AuthTime now) {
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

typedef const Provider *ProviderHandle;
typedef const ProviderSigner *SignerHandle;
ProviderHandle WIN(WTHelperProvDataFromStateData, 4) WTHelperProvDataFromStateData(uintptr_t handle) {
    lock();
    const State *slot = &states[handle & (MAX_STATES - 1)];
    const Provider *result = slot->view && slot->handle == handle ? &slot->view->provider : NULL;
    unlock();
    return result;
}

SignerHandle WIN(WTHelperGetProvSignerFromChain, 16)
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

typedef const ProviderCert *CertHandle;
CertHandle WIN(WTHelperGetProvCertFromChain, 8) WTHelperGetProvCertFromChain(const ProviderSigner *signer, u32 index) {
    const ProviderCert *result = NULL;
    lock();
    for (u32 i = 0; signer && i < MAX_STATES; i++) {
        View *v = states[i].view;
        if (v && signer == &v->signer && index < sizeof v->certs / sizeof *v->certs) result = &v->certs[index];
    }
    unlock();
    return result;
}
int wxe_trust_owns(const WxeCertContext *context) {
    int found = 0;
    lock();
    for (u32 i = 0; i < MAX_STATES; i++) {
        View *v = states[i].view;
        for (u32 j = 0; v && j < sizeof v->contexts / sizeof *v->contexts; j++) found |= context == &v->contexts[j];
    }
    unlock();
    return found;
}

typedef struct {
    u32 size, flags;
    const void *extra;
} Policy;
typedef struct {
    u32 size, error, chain, element;
    void *extra;
} PolicyResult;

static void wxe_load_trust(AuthStore *store);
static void wxe_free_trust(AuthStore *store);
#include "tls_chain.h"
#ifdef _WIN64
// Apply the same server-auth EKU and signed CRL policy as WinTrust.
u32 wxe_validate_tls(const u8 *const *der, const u32 *sizes, u32 count, const char *host, u32 flags) {
    if (!count || count > 16) return AUTH_UNTRUSTED_ROOT;
    TlsChain *v = malloc(sizeof *v);
    if (!v) return 0x8007000eu;
    memset(v, 0, sizeof *v);
    v->refs = 1;
    u32 status = AUTH_UNTRUSTED_ROOT;
    if (!tls_date(v, NULL)) goto finish;
    for (u32 i = 0; i < count; ++i) {
        v->certs[i] = CertCreateCertificateContext(1, der[i], sizes[i]);
        if (!v->certs[i]) goto finish;
        ++v->count;
    }
    if (tls_anchor(v)) status = tls_check(v, host);
    if (!status && (flags & 0x700)) {
        status = tls_revocation(v, 15000);
        if (status == (u32)AUTH_OFFLINE && (flags & 0x1800) == 0x1800) status = 0;
    }
finish:
    tls_drop(v);
    return status;
}
#endif

int WIN(CertVerifyCertificateChainPolicy, 16)
    CertVerifyCertificateChainPolicy(uintptr_t policy, const Chain *chain, const Policy *params, PolicyResult *out) {
    // Both sizes are minimums. The class library of .NET Framework declares
    // the two indexes with 64 bits, which makes its result larger.
    // Some callers read only the result. Without an answer it is a failure.
    if (out && out->size >= sizeof *out && !out->extra) out->error = 0x800b010au;
    if (policy == 4 && out && out->size >= sizeof *out && !out->extra && chain && params &&
        params->size >= sizeof *params) return tls_policy(chain, params, out);
    if (!out || out->size < sizeof *out || out->extra || !chain ||
        (params && (params->size < sizeof *params || params->extra))) {
        SetLastError(87);
        return 0;
    }
    u32 flags = params ? params->flags : 0;
    // A recorded chain has passed every check, so it meets the base (1) and the
    // Authenticode policy (2) whatever errors the flags would let pass. For
    // CERT_CHAIN_POLICY_MICROSOFT_ROOT (7) all states have been checked
    // against the pinned production roots, never test roots.
    if ((policy != 7 || (flags & ~0x70000u)) && ((policy != 1 && policy != 2) || (flags & ~0xffffu))) {
        SetLastError(50);
        return 0;
    }
    TlsChain *built = tls_find(chain, 1);
    if (built) return chain_policy(built, (u32)policy, flags, out);
    int valid = 0, application_root = 0;
    lock();
    for (u32 i = 0; i < MAX_STATES; i++) {
        const State *state = &states[i];
        View *v = state->view;
        if (v && chain == &v->chain) {
            u8 digest[32];
            view_hash(state, digest);
            application_root = state->application_root;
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
    if (policy == 7 && !!(flags & 0x20000u) != application_root)
        *out = (PolicyResult){out->size, AUTH_UNTRUSTED_ROOT, 0, 2, 0};
    else
        *out = (PolicyResult){out->size, 0, UINT32_MAX, UINT32_MAX, 0};
    return 1;
}

static int read_exact(void *file, void *target, u32 n) {
    for (u32 pos = 0; pos < n;) {
        u32 count;
        if (!ReadFile((uintptr_t)file, (u8 *)target + pos, n - pos, &count, NULL) || !count || count > n - pos)
            return 0;
        pos += count;
    }
    return 1;
}

static Bytes load(const u16 *path, u32 max) {
    Bytes result = {0};
    uintptr_t file = CreateFileW(path, 0x80000000u, 1, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX)
        return result;
    int64_t n;
    if (GetFileSizeEx(file, &n) && n > 0 && n <= max) {
        u8 *bytes = malloc((u32)n);
        if (bytes && read_exact((void *)file, bytes, (u32)n))
            result = (Bytes){bytes, (u32)n};
        else
            free(bytes);
    }
    CloseHandle(file);
    return result;
}

static void wxe_load_trust(AuthStore *store) {
    u16 t[8] = {0};
    GetSystemTime(t);
    store->now.date = t[0] * 10000u + t[1] * 100u + t[3];
    store->now.clock = t[4] * 10000u + t[5] * 100u + t[6];
    // Independent verification of the full DER fingerprint and all
    // signed revocation lists is mandatory even for user-supplied files.
    store->root = load(L"C:\\Windows\\WXETrust\\msroot2010.crt", 16384);
    if (!store->root.n)
        return;
    store->root_crl = load(L"C:\\Windows\\WXETrust\\root.crl", 1024 * 1024);
    store->signing_crl = load(L"C:\\Windows\\WXETrust\\codesign.crl", 1024 * 1024);
    store->timestamp_crl = load(L"C:\\Windows\\WXETrust\\timestamp.crl", 1024 * 1024);
    store->root2011 = load(L"C:\\Windows\\WXETrust\\msroot2011.crt", 16384);
    store->root2011_crl = load(L"C:\\Windows\\WXETrust\\root2011.crl", 1024 * 1024);
    store->signing2011_crl = load(L"C:\\Windows\\WXETrust\\codesign2011.crl", 1024 * 1024);
    store->signing2024_crl[0] = load(L"C:\\Windows\\WXETrust\\codesign2024.crl", 1024 * 1024);
    store->signing2024_crl[1] = load(L"C:\\Windows\\WXETrust\\wincodesign2024.crl", 1024 * 1024);
}

static void wxe_free_trust(AuthStore *store) {
    free((void *)store->root.p);
    free((void *)store->root2011.p);
    free((void *)store->root_crl.p);
    free((void *)store->root2011_crl.p);
    free((void *)store->signing_crl.p);
    free((void *)store->signing2011_crl.p);
    free((void *)store->signing2024_crl[0].p);
    free((void *)store->signing2024_crl[1].p);
    free((void *)store->timestamp_crl.p);
}

static int read_bytes(void *context, void *target, u32 count) {
    Bytes *bytes = context;
    if (count > bytes->n)
        return 0;
    memcpy(target, bytes->p, count);
    bytes->p += count;
    bytes->n -= count;
    return 1;
}

// Verify the exact bytes that the catalog database will persist or
// search, including timestamp, both trust chains and current revocation.
u32 wxe_trust_catalog(Bytes bytes) {
    AuthStore store = {0};
    wxe_load_trust(&store);
    u32 status = auth_file(&bytes, read_bytes, bytes.n, &store);
    wxe_free_trust(&store);
    return status;
}

// The checks cover the whole chain with its revocation lists, so flags that
// ask for less, for no user interface or for cached lists change nothing. Only
// the SHA-1 profile has no such lists and refuses callers that want them.
enum { TRUST_FLAGS = 0x1000 | 0x2000 | 0x100 | 0x80 | 0x40 | 0x20 | 0x10 };
u32 WIN(WinVerifyTrust, 12) WinVerifyTrust(uintptr_t window, const void *action, Trust *data) {
    if (!action || memcmp(action, generic_v2, sizeof generic_v2))
        return 0x800b0002; // TRUST_E_ACTION_UNKNOWN
    if (!data || (data->size != offsetof(Trust, settings) && data->size != sizeof *data))
        return 0x80070057;
    if (data->action == 2) // WTD_STATEACTION_CLOSE
        return release(data);
    if (data->choice != 1 || data->action > 1 || data->state || data->policy || data->sip ||
        data->revocation > 1 || data->context > 1 || (data->flags & ~(u32)TRUST_FLAGS) ||
        (data->size == sizeof *data && data->settings))
        return AUTH_UNSUPPORTED;
    const FileInfo *info = data->file;
    if (!info || info->size != sizeof *info || !info->path || !*info->path)
        return 0x80070057;
    if (info->subject)
        return AUTH_UNSUPPORTED;
    // The caller's own handle names the bytes to check. Its position is kept.
    uintptr_t handle = info->file ? info->file : CreateFileW(info->path, 0x80000000u, 1, NULL, 3, 0, 0);
    int64_t size, position = 0;
    if (handle == UINTPTR_MAX || (info->file && (!SetFilePointerEx(handle, 0, &position, 1) ||
                                                !SetFilePointerEx(handle, 0, NULL, 0))))
        return AUTH_NOT_READABLE;
    u32 status = AUTH_NOT_READABLE;
    if (GetFileSizeEx(handle, &size) && size >= 0 && size <= UINT32_MAX) {
        AuthStore store = {0};
        State state = {0};
        wxe_load_trust(&store);
        // WTD_REVOKE_NONE without a flag that checks revocation anyway.
        store.legacy = !data->revocation && !(data->flags & (0x20 | 0x40 | 0x80));
        if (data->action == 1) {
            store.record = record;
            store.context = &state;
        }
        status = auth_file((void *)handle, read_exact, (u32)size, &store);
        if (!status && store.record)
            status = publish(state, data, window, store.now);
        wxe_free_trust(&store);
    }
    if (info->file)
        SetFilePointerEx(handle, position, NULL, 0);
    else
        CloseHandle(handle);
    return status;
}

#ifdef _WIN64
// Is this file signed below one of Microsoft's roots? The answer for the
// loader, which like Windows does not ask for revocation lists: they are the
// last step, so AUTH_OFFLINE means that everything before them was right.
int wxe_microsoft_file(const u16 *path) {
    uintptr_t file = CreateFileW(path, 0x80000000u, 1, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX) return 0;
    int64_t size;
    u32 status = AUTH_NOT_READABLE;
    if (GetFileSizeEx(file, &size) && size >= 0 && size <= UINT32_MAX) {
        AuthStore store = {0};
        wxe_load_trust(&store);
        status = auth_file((void *)file, read_exact, (u32)size, &store);
        wxe_free_trust(&store);
    }
    CloseHandle(file);
    return !status || status == (u32)AUTH_OFFLINE;
}
#endif
