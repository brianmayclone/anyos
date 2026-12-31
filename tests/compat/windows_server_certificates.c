// SPDX-License-Identifier: MIT
// WinHTTP, Schannel, chains and the TLS policy agree on public servers whose
// certificates have a known fault. Needs the Internet (badssl.com, ssl.com, microsoft.com). The exit
// code is 0, 10 * server + check or 100000 * server + the error of WinHTTP.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uint8_t Byte;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(U);
API(U) GetLastError(void);
API(void) Sleep(U);
typedef void(__stdcall *Notify)(H, uintptr_t, U, void *, U);
API(H) WinHttpOpen(const W *, U, const W *, const W *, U);
API(H) WinHttpConnect(H, const W *, W, U);
API(H) WinHttpOpenRequest(H, const W *, const W *, const W *, const W *, const W *const *, U);
API(Notify) WinHttpSetStatusCallback(H, Notify, U, uintptr_t);
API(int) WinHttpSendRequest(H, const W *, U, const void *, U, U, uintptr_t);
API(int) WinHttpReceiveResponse(H, void *);
API(int) WinHttpCloseHandle(H);
#define CHECK(n, x) do { if (!(x)) ExitProcess(at * 10 + (n)); } while (0)

static const struct {
    const W *wide;
    const char *name;
    U fault;    // for the callback of WinHTTP, 0 for a good server
    U schannel; // result of the last step
    U policy;   // result of CERT_CHAIN_POLICY_SSL
} servers[] = {
    {L"sha256.badssl.com", "sha256.badssl.com", 0, 0, 0},
    // The server leaves out a certificate, which anyOS gets by itself.
    {L"incomplete-chain.badssl.com", "incomplete-chain.badssl.com", 0, 0, 0},
    {L"expired.badssl.com", "expired.badssl.com", 0x20, 0x80090328, 0x800b0101},
    {L"wrong.host.badssl.com", "wrong.host.badssl.com", 0x10, 0x80090322, 0x800b010f},
    {L"self-signed.badssl.com", "self-signed.badssl.com", 8, 0x80090325, 0x800b0109},
    {L"untrusted-root.badssl.com", "untrusted-root.badssl.com", 8, 0x80090325, 0x800b0109},
    {L"revoked-rsa-dv.ssl.com", "revoked-rsa-dv.ssl.com", 4, 0x80092010, 0x800b010c},
    // Only Windows programs trust the authority of this one.
    {L"msedge.api.cdp.microsoft.com", "msedge.api.cdp.microsoft.com", 0, 0, 0},
};
static U at, fault;
static void __stdcall notify(H h, uintptr_t context, U event, void *data, U n) {
    (void)h, (void)context, (void)n;
    if (event == 0x10000) fault = *(U *)data;
}

#ifdef _WIN64
typedef struct { uintptr_t id, tag; } Handle;
typedef struct { U size, type; void *data; } Buffer;
typedef struct { U version, count; Buffer *buffers; } Buffers;
typedef struct {
    U version, format, certs;
    void *list, *store;
    U mappers;
    void *mapper;
    U lifetime, flags, count;
    void *settings;
} Credentials;
typedef struct { U encoding; const Byte *der; U size; void *info; H store; } Certificate;
typedef struct { U size, errors; } Chain;
typedef struct { U size, auth, checks; const W *host; } Ssl;
typedef struct { U size, flags; const Ssl *ssl; } Policy;
typedef struct { U size, error, chain, element; void *extra; } Result;
typedef struct { U size, unused[17]; } Wanted;
struct Address {
    int flags, family, type, protocol;
    uintptr_t len;
    char *canon;
    Byte *addr;
    struct Address *next;
};
API(int) getaddrinfo(const char *, const char *, const struct Address *, struct Address **);
API(void) freeaddrinfo(struct Address *);
API(int) WSAStartup(uint16_t, void *);
API(uintptr_t) socket(int, int, int);
API(int) connect(uintptr_t, void *, int);
API(int) closesocket(uintptr_t);
API(int) recv(uintptr_t, void *, int, int);
API(int) send(uintptr_t, const void *, int, int);
API(U) AcquireCredentialsHandleA(void *, const char *, U, void *, Credentials *, void *, void *, Handle *, void *);
API(U) InitializeSecurityContextA(Handle *, Handle *, const char *, U, U, U, Buffers *, U, Handle *, Buffers *, U *, void *);
API(U) DeleteSecurityContext(Handle *);
API(U) FreeCredentialsHandle(Handle *);
API(U) FreeContextBuffer(void *);
API(U) QueryContextAttributesA(Handle *, U, void *);
API(int) CertGetCertificateChain(H, const Certificate *, const uint64_t *, H, Wanted *, U, void *, const Chain **);
API(void) CertFreeCertificateChain(const Chain *);
API(int) CertFreeCertificateContext(const Certificate *);
API(int) CertVerifyCertificateChainPolicy(H, const Chain *, const Policy *, Result *);

static Byte input[65536];
enum { LOST = 1 }; // The connection ended, no result of SSPI
// Shake hands. flags 8 leaves the judgement to this program.
static U attempt(const char *host, U flags, Handle *cred, Handle *ctx) {
    Credentials c = {.version = 5, .flags = 0x10 | flags};
    CHECK(3, !AcquireCredentialsHandleA(NULL, "Schannel", 2, NULL, &c, NULL, NULL, cred, NULL));
    struct Address hints = {.family = 2, .type = 1, .protocol = 6}, *a = NULL;
    CHECK(4, !getaddrinfo(host, "443", &hints, &a) && a);
    uintptr_t s = socket(2, 1, 6);
    int failed = connect(s, a->addr, (int)a->len);
    freeaddrinfo(a);
    if (failed) {
        closesocket(s);
        FreeCredentialsHandle(cred);
        return LOST;
    }
    Buffer in[2], out = {0};
    Buffers src = {0, 2, in}, dst = {0, 1, &out};
    U attrs, n = 0, result = InitializeSecurityContextA(cred, NULL, host, 0x811c, 0, 0, NULL, 0, ctx, &dst, &attrs, NULL);
    while (result == 0x90312 || result == 0x80090318) {
        if (out.size) {
            CHECK(4, send(s, out.data, (int)out.size, 0) == (int)out.size);
            FreeContextBuffer(out.data);
        }
        out = (Buffer){0};
        int got = recv(s, input + n, (int)(sizeof input - n), 0);
        if (got <= 0) {
            result = LOST;
            break;
        }
        n += (U)got;
        in[0] = (Buffer){n, 2, input};
        in[1] = (Buffer){0};
        result = InitializeSecurityContextA(cred, ctx, host, 0x811c, 0, 0, &src, 0, NULL, &dst, &attrs, NULL);
        if (result != 0x90312) continue;
        U rest = in[1].type == 5 ? in[1].size : 0;
        for (U i = 0; i < rest; ++i) input[i] = ((Byte *)in[1].data)[i];
        n = rest;
    }
    closesocket(s);
    return result;
}
static U handshake(const char *host, U flags, Handle *cred, Handle *ctx) {
    U result = LOST;
    for (int tries = 0; tries < 4 && result == LOST; ++tries) result = attempt(host, flags, cred, ctx);
    CHECK(4, result != LOST);
    return result;
}
static void end(Handle *cred, Handle *ctx) {
    DeleteSecurityContext(ctx);
    FreeCredentialsHandle(cred);
}
static U policy(const Chain *chain, const W *host, U checks) {
    Ssl ssl = {sizeof ssl, 2, checks, host};
    Policy want = {sizeof want, 0, &ssl};
    Result result = {sizeof result, 1, 0, 0, NULL}, unsized = {0, 1, 0, 0, NULL};
    CHECK(8, CertVerifyCertificateChainPolicy(4, chain, &want, &result));
    // Go programs leave out the size. The answer has to be the same.
    CHECK(8, CertVerifyCertificateChainPolicy(4, chain, &want, &unsized) && unsized.error == result.error);
    return result.error;
}
static void session(void) {
    Handle cred, ctx;
    CHECK(5, handshake(servers[at].name, 0x20, &cred, &ctx) == servers[at].schannel);
    end(&cred, &ctx);
    CHECK(6, !handshake(servers[at].name, 8, &cred, &ctx));
    const Certificate *leaf = NULL;
    const Chain *chain = NULL;
    static Wanted wanted = {sizeof(Wanted), {0}};
    CHECK(7, !QueryContextAttributesA(&ctx, 0x53, &leaf) && leaf);
    // 0x80 asks for lower quality chains as well, as Go programs do.
    CHECK(7, CertGetCertificateChain(0, leaf, NULL, leaf->store, &wanted, 0x80, NULL, &chain) && chain);
    // A chain does not know the server yet, so a wrong name is no error there.
    U error = servers[at].policy;
    CHECK(8, !chain->errors == (!error || error == 0x800b010f));
    CHECK(8, policy(chain, servers[at].wide, 0) == error);
    CHECK(9, policy(chain, L"another.invalid", 0) != 0);
    CertFreeCertificateChain(chain);
    CertFreeCertificateContext(leaf);
    end(&cred, &ctx);
}
#endif

static H net;
// A lost connection says nothing about certificates, so try again.
static void web(void) {
    U error = 0;
    for (int tries = 0; tries < 4; ++tries) {
        H to = WinHttpConnect(net, servers[at].wide, 443, 0);
        H r = WinHttpOpenRequest(to, L"HEAD", L"/", NULL, NULL, NULL, 0x800000);
        CHECK(1, r && WinHttpSetStatusCallback(r, notify, 0x10000, 0) != (Notify)(uintptr_t)-1);
        fault = 0;
        int ok = WinHttpSendRequest(r, NULL, 0, NULL, 0, 0, 0) && WinHttpReceiveResponse(r, NULL);
        error = ok ? 0 : GetLastError();
        WinHttpCloseHandle(r);
        WinHttpCloseHandle(to);
        // The list of revoked certificates may still be on its way.
        if (!error && servers[at].fault == 4) Sleep(3000);
        else if (!error || error == 12175) break;
    }
    if (error != (servers[at].fault ? 12175u : 0)) ExitProcess(at * 100000 + error);
    CHECK(2, fault == servers[at].fault);
}

void start(void) {
    net = WinHttpOpen(L"WXE", 1, NULL, NULL, 0);
#ifdef _WIN64
    static Byte winsock[1024];
    CHECK(1, !WSAStartup(0x202, winsock));
#endif
    for (at = 0; at < sizeof servers / sizeof *servers; ++at) {
        web();
#ifdef _WIN64
        session();
#endif
    }
    ExitProcess(0);
}
