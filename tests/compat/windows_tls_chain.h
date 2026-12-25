// SPDX-License-Identifier: MIT
#include "tls_inputs.h"
typedef struct { U size, errors; } Chain;
typedef struct { U size, auth, checks; const unsigned short *host; } Ssl;
typedef struct { U size, flags; const Ssl *ssl; } Policy;
typedef struct { U size, error, chain, element; void *extra; } Result;
typedef struct { U size, unused[17]; } Parameters;
API int CertGetCertificateChain(Handle, Ptr, const uint64_t *, Handle, Parameters *, U, void *, const Chain **);
API void CertFreeCertificateChain(const Chain *);
API int CertVerifyCertificateChainPolicy(Handle, const Chain *, const Policy *, Result *);

static void check_server_chain(void) {
    Handle tmp = CertOpenStore(2, 0, 0, 0, 0);
    Ptr leaf = CertCreateCertificateContext(1, certs[0].data, certs[0].size);
    if (!tmp || !leaf) ExitProcess(20);
    for (U i = 1; i < sizeof certs / sizeof *certs; ++i)
        if (!CertAddEncodedCertificateToStore(tmp, 1, certs[i].data, certs[i].size, 4, 0))
            ExitProcess(21);
    static Parameters params = {sizeof(Parameters), {0}};
    const Chain *chain;
    // Without a signed list for each certificate the state stays unknown.
    if (!CertGetCertificateChain(0, leaf, 0, tmp, &params, 0xa0000000, 0, &chain) ||
        !chain || chain->errors != 0x01000040) ExitProcess(22);
    CertFreeCertificateChain(chain);
    // Missing issuers are fetched from the address in the certificate. Without
    // the Internet the authority stays unknown, nothing else may come out.
    if (!CertGetCertificateChain(0, leaf, 0, 0, &params, 0, 0, &chain) ||
        !chain || (chain->errors && chain->errors != 32)) ExitProcess(23);
    CertFreeCertificateChain(chain);
    uint64_t before = 116760096000000000ULL;
    if (!CertGetCertificateChain(0, leaf, &before, tmp, &params, 0, 0, &chain) ||
        !chain || !(chain->errors & 1)) ExitProcess(24);
    CertFreeCertificateChain(chain);
#ifdef WXE_TEST_CRL
    const U checks = 0x48000001;
#else
    const U checks = 0;
#endif
    if (!CertGetCertificateChain(0, leaf, 0, tmp, &params, checks, 0, &chain) ||
        !chain || chain->errors) ExitProcess(25);
    if (!CertFreeCertificateContext(leaf) || !CertCloseStore(tmp, 0)) ExitProcess(26);
    Ssl ssl = {sizeof(Ssl), 2, 0, server_name};
    Policy policy = {sizeof(Policy), 0, &ssl};
    Result result = {sizeof(Result), 1, 0, 0, 0};
    if (!CertVerifyCertificateChainPolicy(4, chain, &policy, &result) || result.error)
        ExitProcess(27);
    ssl.host = L"unrelated.invalid";
    if (!CertVerifyCertificateChainPolicy(4, chain, &policy, &result) ||
        result.error != 0x800b010fU) ExitProcess(28);
    // The class library of .NET Framework ignores everything but the name.
    policy.flags = 0xfff & ~0x40;
    if (!CertVerifyCertificateChainPolicy(4, chain, &policy, &result) ||
        result.error != 0x800b010fU) ExitProcess(30);
    policy.flags = 0x40;
    if (!CertVerifyCertificateChainPolicy(4, chain, &policy, &result) || result.error) ExitProcess(31);
    policy.flags = 0;
    ssl.checks = 0x1000;
    if (!CertVerifyCertificateChainPolicy(4, chain, &policy, &result) || result.error) ExitProcess(32);
    // No answer must never read as success.
    ssl.checks = 1;
    result.error = 0;
    if (CertVerifyCertificateChainPolicy(4, chain, &policy, &result) || !result.error) ExitProcess(33);
    ssl.checks = 0;
    CertFreeCertificateChain(chain);
    if (CertVerifyCertificateChainPolicy(4, chain, &policy, &result)) ExitProcess(29);
}
