// SPDX-License-Identifier: MIT
// WinVerifyTrust for file-based Authenticode. No UI, catalog lookup or
// provider callbacks. A result other than zero is always a failed check.
#include "wintrust.h"
#include "error_report.h"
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
    struct Settings *settings;
} Trust;
_Static_assert(sizeof(Trust) == (sizeof(void *) == 4 ? 52 : 88), "WINTRUST_DATA");
// CERT_STRONG_SIGN_PARA and WINTRUST_SIGNATURE_SETTINGS
typedef struct {
    u32 size, choice;
    const char *oid;
} Strong;
typedef struct Settings {
    u32 size, index, flags, others, checked;
    const Strong *policy;
} Settings;
_Static_assert(sizeof(Settings) == (sizeof(void *) == 4 ? 24 : 32), "WINTRUST_SIGNATURE_SETTINGS");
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
    ProviderCert certs[AUTH_CHAIN];
    Chain chain;
    const Simple *first;
    Simple simple;
    const Element *list[AUTH_CHAIN];
    Element elements[AUTH_CHAIN];
    WxeCertContext contexts[AUTH_CHAIN];
    u8 records[];
} View;

enum { MAX_STATES = 16 };
// The caller's state handle is the address of the provider data, as in Windows:
// some programs read it without WTHelperProvDataFromStateData. It is only ever
// compared here, never followed.
typedef struct {
    u32 size;
    View *view;
    u8 digest[32];
    int root_kind;
} State;
static State states[MAX_STATES];
static unsigned char busy;

static void lock(void) {
    while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void unlock(void) { __atomic_clear(&busy, __ATOMIC_RELEASE); }

static State *state_of(uintptr_t handle) {
    for (u32 i = 0; handle && i < MAX_STATES; i++)
        if (states[i].view && handle == (uintptr_t)&states[i].view->provider) return &states[i];
    return NULL;
}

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

static int record(void *context, const AuthCertificate *const chain[AUTH_CHAIN],
                  const Signer *signer, AuthTime at, int root_kind) {
    State *state = context;
    u32 count = 0, size = wxe_auth_records(chain, signer, NULL, NULL);
    while (count < AUTH_CHAIN && chain[count]) ++count;
    if (!size || size > 2 * 1024 * 1024)
        return 0;
    state->root_kind = root_kind;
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
    v->signer.count = count;
    v->signer.certs = v->certs;
    v->signer.signer = v->records;
    v->signer.chain = &v->chain;
    v->chain.size = sizeof(Chain);
    v->chain.count = 1;
    v->chain.chains = &v->first;
    v->first = &v->simple;
    v->simple.size = sizeof(Simple);
    v->simple.count = count;
    v->simple.elements = v->list;
    for (u32 i = 0; i < count; i++) {
        v->list[i] = &v->elements[i];
        v->elements[i].size = sizeof(Element);
        v->elements[i].cert = &v->contexts[i];
        v->certs[i].size = sizeof(ProviderCert);
        v->certs[i].cert = &v->contexts[i];
        v->certs[i].element = v->list[i];
        v->certs[i].trusted_root = v->certs[i].self_signed = i == count - 1;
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
        states[i] = state;
        unlock();
        data->state = (uintptr_t)&view->provider;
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
    State *slot = state_of(data->state);
    if (!slot) {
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
    const State *slot = state_of(handle);
    const Provider *result = slot ? &slot->view->provider : NULL;
    unlock();
#ifdef _WIN64
    wxe_report_values("WTHelperProvDataFromStateData", 2, (const u32[]){(u32)handle, result != NULL});
#endif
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
#ifdef _WIN64
    wxe_report_values("WTHelperGetProvSignerFromChain", 4, (const u32[]){index, counter, counter_index, result != NULL});
#endif
    return result;
}

typedef const ProviderCert *CertHandle;
CertHandle WIN(WTHelperGetProvCertFromChain, 8) WTHelperGetProvCertFromChain(const ProviderSigner *signer, u32 index) {
    const ProviderCert *result = NULL;
    lock();
    for (u32 i = 0; signer && i < MAX_STATES; i++) {
        View *v = states[i].view;
        if (v && signer == &v->signer && index < v->signer.count) result = &v->certs[index];
    }
    unlock();
#ifdef _WIN64
    wxe_report_values("WTHelperGetProvCertFromChain", 2, (const u32[]){index, result != NULL});
#endif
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

#include "trust_store.h"
#include "tls_chain.h"
Bytes wxe_download(const char *url, u32 limit, u32 budget) {
    Bytes text = {(const u8 *)url, 0};
    while (url[text.n]) ++text.n;
    return tls_download(text, limit, budget);
}
#ifdef _WIN64
// The common check has accepted this server. A caller that asks for it also
// needs a signed list for each certificate, not only the lists at hand.
u32 wxe_tls_revoked(const u8 *chain, size_t size, u32 flags) {
    if (!(flags & 0x700)) return 0;
    TlsChain *v = malloc(sizeof *v);
    if (!v) return 0x8007000eu;
    memset(v, 0, sizeof *v);
    v->refs = 1;
    for (size_t at = 0; at < size && v->count < 16;) {
        u32 n;
        memcpy(&n, chain + at, 4);
        v->certs[v->count] = CertCreateCertificateContext(1, chain + at + 4, n);
        if (!v->certs[v->count]) break;
        ++v->count;
        at += 4 + n;
    }
    u32 status = v->count && tls_anchor(v) ? tls_revocation(v, 15000) : (u32)AUTH_OFFLINE;
    if (status == (u32)AUTH_OFFLINE && (flags & 0x1800) == 0x1800) status = 0;
    tls_drop(v);
    return status;
}
#endif

int WIN(CertVerifyCertificateChainPolicy, 16)
    CertVerifyCertificateChainPolicy(uintptr_t policy, const Chain *chain, const Policy *params, PolicyResult *out) {
    // Both sizes are minimums. The class library of .NET Framework declares
    // the two indexes with 64 bits, which makes its result larger.
    // Go leaves the size of the result at 0, which Windows accepts.
    if (out && !out->size) out->size = sizeof *out;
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
    int valid = 0, root_kind = AUTH_VENDOR;
    u32 root = 0;
    lock();
    for (u32 i = 0; i < MAX_STATES; i++) {
        const State *state = &states[i];
        View *v = state->view;
        if (v && chain == &v->chain) {
            u8 digest[32];
            view_hash(state, digest);
            valid = !memcmp(state->digest, digest, sizeof digest);
            if (valid) {
                root_kind = state->root_kind;
                root = v->simple.count - 1;
            }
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
    if (policy == 7 && root_kind != (flags & 0x20000u ? AUTH_MICROSOFT_2011 : AUTH_MICROSOFT))
        *out = (PolicyResult){out->size, AUTH_UNTRUSTED_ROOT, 0, root, 0};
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
    wxe_refresh_trust();
    wxe_load_trust(&store);
    u32 status = auth_file(&bytes, read_bytes, bytes.n, &store);
    wxe_free_trust(&store);
    return status;
}

u32 __stdcall CertNameToStrW(u32, const void *, u32, u16 *, u32);
typedef struct {
    u16 *name;
    u32 units;
} SignerName;
static int signer_name(void *context, const AuthCertificate *const chain[AUTH_CHAIN], const Signer *signer, AuthTime at, int other) {
    (void)signer, (void)at, (void)other;
    SignerName *out = context;
    struct { u32 count; const u8 *data; } name = {chain[0]->subject.n, chain[0]->subject.p};
    // CERT_X500_NAME_STR | CERT_NAME_STR_REVERSE_FLAG, as in a manifest.
    u32 n = CertNameToStrW(1, &name, 0x02000003u, NULL, 0);
    return n > 1 && n <= out->units && CertNameToStrW(1, &name, 0x02000003u, out->name, out->units) == n;
}
// The signature of an MSIX package, and the subject of its signer.
u32 wxe_trust_package(Bytes signature, AuthPackage *digests, u16 *publisher, u32 units) {
    SignerName name = {publisher, units};
    AuthStore store = {0};
    wxe_refresh_trust();
    wxe_load_trust(&store);
    store.record = signer_name;
    store.context = &name;
    u32 status = auth_package(signature, &store, digests);
    wxe_free_trust(&store);
    return status;
}

// What a caller may ask for in WINTRUST_SIGNATURE_SETTINGS. The policies of
// Windows for strong signatures want SHA-256 and 2048 bits or more. The checks
// here do so except for the old profile, which is then not used.
static int read_settings(const Settings *s, AuthChoice *choice, int *strong) {
    enum { VERIFY_SPECIFIC = 1, COUNT_OTHERS = 2 };
    if (s->size < sizeof *s || (s->flags & ~(u32)(VERIFY_SPECIFIC | COUNT_OTHERS))) return 0;
    if (s->policy) {
        static const char current[] = "1.3.6.1.4.1.311.72.1.1"; // szOID_CERT_STRONG_SIGN_OS_1, and its prefix
        const Strong *p = s->policy;
        if (p->size < sizeof *p || p->choice != 2 || !p->oid) return 0;
        u32 n = 0;
        while (current[n] && p->oid[n] == current[n]) ++n;
        if (p->oid[n] || (n != sizeof current - 1 && n != sizeof current - 3)) return 0;
        *strong = 1;
    }
    *choice = (AuthChoice){s->index, s->flags & VERIFY_SPECIFIC, 0, 0};
    return 1;
}
// The checks cover the whole chain with its revocation lists, so flags that
// ask for less, for no user interface or for cached lists change nothing. Only
// the SHA-1 profile has no such lists and refuses callers that want them.
enum { TRUST_FLAGS = 0x1000 | 0x2000 | 0x100 | 0x80 | 0x40 | 0x20 | 0x10 };
// The list that a certificate names, for files of other vendors than Microsoft
static uint32_t vendor_revoked(const AuthCertificate *issuer, const AuthCertificate *subject) {
    static const AuthStore none;
    return chain_revocation(issuer, subject, &none, 5000, 0);
}
static u32 verify_trust(uintptr_t window, const void *action, Trust *data) {
    if (!action || memcmp(action, generic_v2, sizeof generic_v2))
        return 0x800b0002; // TRUST_E_ACTION_UNKNOWN
    if (!data || (data->size != offsetof(Trust, settings) && data->size != sizeof *data))
        return 0x80070057;
    if (data->action == 2) // WTD_STATEACTION_CLOSE
        return release(data);
    if (data->choice != 1 || data->action > 1 || data->state || data->policy || data->sip ||
        data->revocation > 1 || data->context > 1 || (data->flags & ~(u32)TRUST_FLAGS))
        return AUTH_UNSUPPORTED;
    Settings *settings = data->size == sizeof *data ? data->settings : NULL;
    AuthChoice choice;
    int strong = 0;
    if (settings && !read_settings(settings, &choice, &strong))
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
        wxe_refresh_trust();
        wxe_load_trust(&store);
        // SHA-1 has no revocation lists here. WTD_REVOKE_NONE needs none. With
        // WTD_CACHE_ONLY_URL_RETRIEVAL a list that is not there is no error
        // either: Windows allows that by default (WTPF_OFFLINEOK_IND and _COM).
        store.legacy = !strong && !data->revocation && (!(data->flags & (0x20 | 0x40 | 0x80)) || (data->flags & 0x1000));
        if (!store.legacy && !strong) store.revoked = vendor_revoked;
        store.anchor = wxe_tls_root;
        store.choice = settings ? &choice : NULL;
        if (data->action == 1) {
            store.record = record;
            store.context = &state;
        }
        status = auth_file((void *)handle, read_exact, (u32)size, &store);
        if (!status && store.record)
            status = publish(state, data, window, store.now);
        if (settings) {
            settings->others = choice.others;
            settings->checked = choice.checked;
        }
        wxe_free_trust(&store);
    }
    if (info->file)
        SetFilePointerEx(handle, position, NULL, 0);
    else
        CloseHandle(handle);
    return status;
}

u32 WIN(WinVerifyTrust, 12) WinVerifyTrust(uintptr_t window, const void *action, Trust *data) {
    u32 status = verify_trust(window, action, data);
#ifdef _WIN64
    // Programs show a refusal as something else, or not at all.
    if (data)
        wxe_report_values("WinVerifyTrust", 10, (const u32[]){status, data->size, data->ui, data->revocation, data->choice,
            data->action, data->flags, data->context, data->size == sizeof *data && data->settings, (u32)data->state});
#endif
    return status;
}
// The same with a declared type of the data. OneDrive's setup calls it.
// WinVerifyTrust() knows its actions, programs cannot add one of their own.
int WIN(WintrustAddActionID, 12) WintrustAddActionID(const void *action, u32 flags, const void *provider) {
    (void)flags;
    SetLastError(action && provider ? 50 : 87);
    return 0;
}
int WIN(WintrustRemoveActionID, 4) WintrustRemoveActionID(const void *action) {
    SetLastError(action ? 2 : 87);
    return 0;
}
u32 WIN(WinVerifyTrustEx, 12) WinVerifyTrustEx(uintptr_t window, const void *action, Trust *data) {
    return WinVerifyTrust(window, action, data);
}

#ifdef _WIN64
// Is this file signed below one of Microsoft's roots? The answer for the
// loader, which like Windows does not ask for revocation lists: they are the
// last step, so AUTH_OFFLINE means that everything before them was right.
static int microsoft_file(const u16 *path, const Bytes *purposes) {
    uintptr_t file = CreateFileW(path, 0x80000000u, 1, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX) return 0;
    int64_t size;
    u32 status = AUTH_NOT_READABLE;
    if (GetFileSizeEx(file, &size) && size >= 0 && size <= UINT32_MAX) {
        AuthStore store = {0};
        wxe_load_trust(&store);
        store.purposes = purposes;
        status = auth_file((void *)file, read_exact, (u32)size, &store);
        wxe_free_trust(&store);
    }
    CloseHandle(file);
    return !status || status == (u32)AUTH_OFFLINE;
}
int wxe_microsoft_file(const u16 *path) { return microsoft_file(path, NULL); }
// Windows runs a program as a protected process only if Microsoft signed it
// for that: as such a process, as a light one, or as a generator of code.
int wxe_protected_file(const u16 *path) {
    static const u8 full[] = {43, 6, 1, 4, 1, 130, 55, 10, 3, 24}, light[] = {43, 6, 1, 4, 1, 130, 55, 10, 3, 22},
                    generator[] = {43, 6, 1, 4, 1, 130, 55, 76, 5, 1};
    const Bytes purposes[] = {{full, sizeof full}, {light, sizeof light}, {generator, sizeof generator}, {0}};
    return microsoft_file(path, purposes);
}
#endif
