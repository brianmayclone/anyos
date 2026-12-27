// SPDX-License-Identifier: MIT
// Read documented Win64 member offsets independently of WXE's declarations.
// Returned structures and all embedded pointers are valid only until CLOSE.
static U *ptr64(const void *base, size_t offset) {
    return *(U *const *)((const Byte *)base + offset);
}

static int verified_provider(U *provider, const void *data, U *params, U *result) {
    if (!provider || provider[0] != 240 || ptr64(provider, 8) != data ||
        provider[30] != 1 || WTHelperGetProvSignerFromChain(provider, 1, 0, 0) ||
        WTHelperGetProvSignerFromChain(provider, 0, 1, 0))
        return 0;
    U *signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
    if (!signer || ptr64(provider, 128) != signer || signer[0] != 64 || signer[3] != 3 ||
        !ptr64(signer, 16) || !ptr64(signer, 32) || signer[10] || !ptr64(signer, 56))
        return 0;
    U *chain = ptr64(signer, 56);
    if (chain[0] != 72 || chain[1] || chain[3] != 1 || !ptr64(chain, 16))
        return 0;
    U *simple = ptr64(ptr64(chain, 16), 0);
    if (!simple || simple[3] != 3 || !ptr64(simple, 16))
        return 0;
    for (U i = 0; i < 3; i++) {
        U *cert = ptr64(signer, 16) + i * 22;
        U *element = ptr64(ptr64(simple, 16), i * 8);
        U *context = ptr64(cert, 8);
        if (cert[0] != 88 || !context || cert[5] != (i == 2) ||
            !element || element != ptr64(cert, 80) || ptr64(element, 8) != context)
            return 0;
        U *info = ptr64(context, 24);
        if (!ptr64(context, 8) || *(Byte *)ptr64(context, 8) != 0x30 || !context[4] ||
            !info || info[0] != 2 || !info[2] || !info[12] || !info[20] || !info[48])
            return 0;
    }
    if (!CertVerifyCertificateChainPolicy(7, chain, params, result) ||
        result[1] || result[2] != UINT32_MAX || result[3] != UINT32_MAX)
        return 0;
    params[1] = 0x20000;
    if (!CertVerifyCertificateChainPolicy(7, chain, params, result) ||
        result[1] != 0x800b0109 || result[2] || result[3] != 2)
        return 0;
    params[1] = 0;
    if (!CertVerifyCertificateChainPolicy(1, chain, params, result) || result[1] ||
        !CertVerifyCertificateChainPolicy(2, chain, params, result) || result[1] ||
        CertVerifyCertificateChainPolicy(3, chain, params, result))
        return 0;
    chain[1] = 1;
    if (CertVerifyCertificateChainPolicy(7, chain, params, result))
        return 0;
    chain[1] = 0;
    return !CertVerifyCertificateChainPolicy(7, simple, params, result) &&
           CertVerifyCertificateChainPolicy(7, chain, params, result) && !result[1];
}

static int trust_status(const W *path, U expected) {
    const U policy[4] = {0x00aac56b, 0x11d0cd44, 0xc000c28c, 0xee95c24f};
    uintptr_t file[4] = {32, (uintptr_t)path, 0, 0};
    uintptr_t data[11] = {88, 0, 0, 2, 1, (uintptr_t)file, 1, 0, 0, 0x40, 0};
    if (WinVerifyTrustEx(0, NULL, data) != 0x800b0002 || WinVerifyTrust(0, policy, data) != expected)
        return 0;
    Handle handle = data[7];
    U *provider = WTHelperProvDataFromStateData(handle);
    if (provider != (U *)handle) return 0; // programs read it without asking
    _Alignas(8) U params[4] = {16, 0, 0, 0}, result[6] = {24, 1, 0, 0, 0, 0};
    if (expected ? (handle || provider) : !verified_provider(provider, data, params, result))
        return 0;
    U *chain = provider ? ptr64(ptr64(provider, 128), 56) : NULL;
    data[6] = 2;
    if (handle) {
        data[7] = handle ^ ((uintptr_t)1 << 32);
        if (WTHelperProvDataFromStateData(data[7]) || WinVerifyTrust(0, policy, data) != 0x80070006)
            return 0;
        data[7] = handle;
    }
    if (WinVerifyTrust(UINTPTR_MAX, policy, data) || data[7] || WTHelperProvDataFromStateData(handle) ||
        WTHelperGetProvSignerFromChain(provider, 0, 0, 0) ||
        CertVerifyCertificateChainPolicy(7, chain, params, result))
        return 0;
    data[7] = handle;
    return !handle || WinVerifyTrustEx(0, policy, data) == 0x80070006;
}
