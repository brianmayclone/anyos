// SPDX-License-Identifier: MIT
// WinVerifyTrust with WINTRUST_SIGNATURE_SETTINGS, and what a certificate
// chain says about its root and its dates. The files lie beside the program:
//   ms.exe       of Microsoft, with a time and one further signature
//   old.exe      of Microsoft, signed with SHA-1 only
//   late.exe     of another vendor, expired, its time made unreadable
//   foreign.exe  signed below a root of our own, foreignx.exe with an expired
//                certificate (foreign_signature.py)
// Exit code: 0, or the number of the first check that failed.
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef __UINTPTR_TYPE__ uptr;
#define API __declspec(dllimport)
#define STD __stdcall

typedef struct { u32 size, choice; const char *oid; } Strong;
typedef struct { u32 size, index, flags, others, checked; const Strong *policy; } Settings;
typedef struct { u32 size; const u16 *path; uptr file; const u32 *subject; } File;
typedef struct {
    u32 size;
    void *policy, *sip;
    u32 ui, revocation, choice;
    const File *file;
    u32 action;
    uptr state;
    const u16 *url;
    u32 flags, context;
    Settings *settings;
} Trust;
typedef struct { u32 encoding; const u8 *encoded; u32 size; void *info; uptr store; } Cert;
typedef struct { u32 size; const Cert *cert; } ProviderCert;
typedef struct { u32 count; const char **oids; } Usage;
typedef struct { u32 size; struct { u32 kind; Usage usage; } match; } Want;
typedef struct { u32 size, errors, info; } Chain;
typedef struct { u32 size, flags; void *extra; } Policy;
typedef struct { u32 size, error; int chain, element; void *extra; } Result;

API void STD ExitProcess(u32);
API u32 STD GetModuleFileNameW(uptr, u16 *, u32);
API int STD CopyFileW(const u16 *, const u16 *, int);
API int STD DeleteFileW(const u16 *);
API uptr STD CreateFileW(const u16 *, u32, u32, void *, u32, u32, uptr);
API u32 STD SetFilePointer(uptr, int, int *, u32);
API int STD ReadFile(uptr, void *, u32, u32 *, void *);
API int STD WriteFile(uptr, const void *, u32, u32 *, void *);
API int STD CloseHandle(uptr);
API u32 STD WinVerifyTrust(uptr, const void *, Trust *);
API void *STD WTHelperProvDataFromStateData(uptr);
API void *STD WTHelperGetProvSignerFromChain(void *, u32, int, u32);
API ProviderCert *STD WTHelperGetProvCertFromChain(void *, u32);
API int STD CryptQueryObject(u32, const void *, u32, u32, u32, u32 *, u32 *, u32 *, uptr *, uptr *, const void **);
API const Cert *STD CertEnumCertificatesInStore(uptr, const Cert *);
API int STD CertCloseStore(uptr, u32);
API int STD CertGetCertificateChain(uptr, const Cert *, const u32 *, uptr, const Want *, u32, void *, const Chain **);
API void STD CertFreeCertificateChain(const Chain *);
API int STD CertVerifyCertificateChainPolicy(uptr, const Chain *, const Policy *, Result *);

static const u32 NO_SIGNATURE = 0x800b0100, EXPIRED = 0x800b0101, UNTRUSTED = 0x800b0109, BAD_DIGEST = 0x80096010;
static const u32 generic[4] = {0x00aac56b, 0x11d0cd44, 0xc000c28c, 0xee95c24f};
static u16 folder[300], path[340];

static const u16 *beside(const char *name) {
    u32 n = 0;
    for (; folder[n]; ++n) path[n] = folder[n];
    do path[n++] = (u8)*name;
    while (*name++);
    return path;
}
static u32 ask(const char *name, Settings *settings, uptr *state) {
    File file = {sizeof file, beside(name), 0, 0};
    Trust data = {.size = sizeof data, .ui = 2, .choice = 1, .file = &file, .action = state ? 1 : 0, .flags = 0x10,
                  .settings = settings};
    u32 status = WinVerifyTrust(0, generic, &data);
    if (state) *state = data.state;
    return status;
}
static u32 pick(const char *name, u32 index, u32 flags, const Strong *policy, Settings *out) {
    *out = (Settings){sizeof *out, index, flags, 77, 77, policy};
    return ask(name, out, 0);
}
static void leave(uptr state) {
    Trust data = {.size = sizeof data, .ui = 2, .choice = 1, .action = 2, .state = state};
    WinVerifyTrust(0, generic, &data);
}
// The chain of this certificate: the error of a policy, and those of the chain
static const char *purpose; // The one that the chain is asked for
static u32 policy(const Cert *cert, const u32 *at, uptr store, uptr which, u32 *errors) {
    Want want = {sizeof want, {0, {!!purpose, &purpose}}};
    const Chain *chain;
    if (!CertGetCertificateChain(0, cert, at, store, &want, 0, 0, &chain)) return 1;
    *errors = chain->errors;
    Policy how = {sizeof how, 0, 0};
    Result result = {.size = sizeof result, .error = 2};
    if (!CertVerifyCertificateChainPolicy(which, chain, &how, &result)) result.error = 3;
    CertFreeCertificateChain(chain);
    return result.error;
}

static u32 settings(void) {
    static const Strong os1 = {sizeof os1, 2, "1.3.6.1.4.1.311.72.1.1"}, other = {sizeof other, 2, "1.2.3"};
    static const Strong unknown = {sizeof unknown, 3, "1.3.6.1.4.1.311.72.1.1"};
    Settings s;
    if (ask("ms.exe", 0, 0)) return 1;
    if (pick("ms.exe", 0, 2, 0, &s) || s.others != 1 || s.checked) return 2;
    for (u32 i = 0; i < 2; ++i)
        if (pick("ms.exe", i, 3, &os1, &s) || s.others != 1 || s.checked != i) return 3 + i;
    // Behind the last one
    if (pick("ms.exe", 2, 1, 0, &s) != NO_SIGNATURE) return 5;
    if (pick("ms.exe", 0xffffffff, 1, 0, &s) != NO_SIGNATURE) return 6;
    // SHA-1 is good without a policy only.
    if (ask("old.exe", 0, 0)) return 7;
    if (pick("old.exe", 0, 1, 0, &s)) return 8;
    if (!pick("old.exe", 0, 1, &os1, &s) || !pick("old.exe", 0, 0, &os1, &s)) return 9;
    // What is not known is refused, not passed over.
    if (!pick("ms.exe", 0, 0, &other, &s) || !pick("ms.exe", 0, 0, &unknown, &s) || !pick("ms.exe", 0, 8, 0, &s)) return 10;
    s = (Settings){sizeof s - 4, 0, 0, 0, 0, 0};
    if (!ask("ms.exe", &s, 0)) return 11;
    return 0;
}
static u32 refused(void) {
    static const char *const names[] = {"changed.exe", "foreign.exe", "foreignx.exe", "late.exe"};
    u16 target[340];
    const u16 *p = beside("changed.exe");
    for (u32 i = 0; (target[i] = p[i]); ++i) {}
    if (!CopyFileW(beside("ms.exe"), target, 0)) return 20;
    uptr file = CreateFileW(target, 0xc0000000, 0, 0, 3, 0, 0);
    u8 one;
    u32 n;
    if (file == ~(uptr)0 || SetFilePointer(file, 0x2000, 0, 0) != 0x2000 || !ReadFile(file, &one, 1, &n, 0)) return 21;
    one ^= 1;
    if (SetFilePointer(file, 0x2000, 0, 0) != 0x2000 || !WriteFile(file, &one, 1, &n, 0) || n != 1) return 22;
    CloseHandle(file);
    u32 result = 0;
    for (u32 i = 0; i < 4 && !result; ++i) {
        for (u32 how = 0; how < 4 && !result; ++how) {
            Settings s = {sizeof s, 0, how == 1 ? 2 : 1, 0, 0, 0};
            if (how == 3) s.index = 1;
            uptr state = 0;
            u32 status = ask(names[i], how ? &s : 0, &state);
            u32 wanted = how == 3 && i ? NO_SIGNATURE : !i ? BAD_DIGEST : i == 1 ? UNTRUSTED : status;
            if (!status || status != wanted) result = 30 + i * 4 + how;
            if (state) leave(state);
        }
    }
    DeleteFileW(target);
    return result;
}
static u32 chains(void) {
    // 2034: the signer's certificate has ended, the root has not.
    static const u32 at[2] = {0xad8a8000, 0x01e572cf};
    uptr state = 0, store = 0;
    u32 errors = 0;
    if (ask("ms.exe", 0, &state) || !state) return 60;
    void *signer = WTHelperGetProvSignerFromChain(WTHelperProvDataFromStateData(state), 0, 0, 0);
    ProviderCert *leaf = signer ? WTHelperGetProvCertFromChain(signer, 0) : 0;
    if (!leaf || !leaf->cert) return 61;
    if (!CryptQueryObject(1, beside("ms.exe"), 1 << 10, 2, 0, 0, 0, 0, &store, 0, 0)) return 62;
    u32 base = policy(leaf->cert, at, store, 1, &errors);
    if (base != EXPIRED || !(errors & 1)) return 63;
    errors = 0;
    if (policy(leaf->cert, at, store, 7, &errors) || !(errors & 1)) return 64;
    // Setup of Office asks for a purpose that not every signer of Microsoft has.
    // The chain says so, but it ends at the same root.
    purpose = "1.3.6.1.5.5.7.3.4";
    if (policy(leaf->cert, 0, store, 7, &errors) || !(errors & 0x10)) return 69;
    if (policy(leaf->cert, at, store, 7, &errors) || !(errors & 0x10) || !(errors & 1)) return 70;
    if (!policy(leaf->cert, at, store, 1, &errors)) return 71;
    leave(state);
    CertCloseStore(store, 0);
    if (!CryptQueryObject(1, beside("foreign.exe"), 1 << 10, 2, 0, 0, 0, 0, &store, 0, 0)) return 65;
    const Cert *c = 0;
    u32 count = 0;
    while ((c = CertEnumCertificatesInStore(store, c))) {
        ++count;
        errors = 0;
        u32 root = policy(c, 0, store, 7, &errors);
        if (!root || !errors) return 66;
        purpose = 0;
        if (!policy(c, 0, store, 7, &errors) || !errors) return 72;
        if (!policy(c, 0, store, 1, &errors) || !policy(c, at, store, 7, &errors)) return 67;
        purpose = "1.3.6.1.5.5.7.3.4";
    }
    CertCloseStore(store, 0);
    return count == 3 ? 0 : 68;
}

void mainCRTStartup(void) {
    u32 n = GetModuleFileNameW(0, folder, 260);
    while (n && folder[n - 1] != '\\') --n;
    folder[n] = 0;
    u32 result = settings();
    if (!result) result = refused();
    if (!result) result = chains();
    ExitProcess(result);
}
