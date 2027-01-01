// SPDX-License-Identifier: MIT
// What Windows programs learn about the root of a file that another vendor than
// Microsoft has signed. vendor.exe beside the program is such a file.
// Exit 0, or the line. 200: the signature itself is refused.
typedef unsigned int U;
typedef unsigned short W;
typedef __UINTPTR_TYPE__ P;
typedef struct { U size; const W *path; P file; const U *subject; } File;
typedef struct {
    U size;
    void *policy, *sip;
    U ui, revocation, choice;
    const File *file;
    U action;
    P state;
    const W *url;
    U flags, context;
    void *settings;
} Trust;
typedef struct { U size, errors, info, count; } Simple;
typedef struct { U size, errors, info, count; const Simple **chains; } Chain;
typedef struct {
    U size, at[2], count;
    const void *certs;
    U type;
    const void *info;
    U error, counters;
    const void *counter_signers;
    const Chain *chain;
} Signer;
typedef struct { U size, flags; void *extra; } Policy;
typedef struct { U size, error, chain, element; void *extra; } Result;
#define API(type) __declspec(dllimport) type __stdcall
API(U) WinVerifyTrust(P, const void *, Trust *);
API(void *) WTHelperProvDataFromStateData(P);
API(const Signer *) WTHelperGetProvSignerFromChain(void *, U, int, U);
API(void *) WTHelperGetProvCertFromChain(const Signer *, U);
API(int) CertVerifyCertificateChainPolicy(P, const Chain *, const Policy *, Result *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

void start(void) {
    enum { MICROSOFT_ROOT = 7 };
    static const U UNTRUSTED = 0x800b0109;
    static const U generic[4] = {0x00aac56b, 0x11d0cd44, 0xc000c28c, 0xee95c24f};
    File file = {sizeof file, L"C:\\vendor.exe", 0, 0};
    Trust data = {.size = sizeof data, .ui = 2, .choice = 1, .file = &file, .action = 1, .flags = 0x10};
    if (WinVerifyTrust(0, generic, &data)) ExitProcess(200);
    const Signer *signer = WTHelperGetProvSignerFromChain(WTHelperProvDataFromStateData(data.state), 0, 0, 0);
    CHECK(signer && signer->chain && signer->chain->count == 1);
    U count = signer->count;
    CHECK((count == 3 || count == 4) && signer->chain->chains[0]->count == count);
    CHECK(WTHelperGetProvCertFromChain(signer, count - 1) && !WTHelperGetProvCertFromChain(signer, count));
    // Neither of the two roots of Microsoft that a program can ask for
    for (U flags = 0; flags <= 0x20000; flags += 0x20000) {
        Policy how = {sizeof how, flags, 0};
        Result result = {.size = sizeof result};
        CHECK(CertVerifyCertificateChainPolicy(MICROSOFT_ROOT, signer->chain, &how, &result));
        CHECK(result.error == UNTRUSTED && !result.chain && result.element == count - 1);
    }
    for (U policy = 1; policy <= 2; ++policy) {
        Result result = {.size = sizeof result, .error = 1};
        CHECK(CertVerifyCertificateChainPolicy(policy, signer->chain, 0, &result) && !result.error);
    }
    data.action = 2;
    CHECK(!WinVerifyTrust(0, generic, &data) && !data.state);
    ExitProcess(0);
}
