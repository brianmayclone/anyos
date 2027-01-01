// SPDX-License-Identifier: MIT
// The issuer of a certificate, and decoders that allocate their result.
extern int wxe_code_certificate(Bytes, AuthCertificate *, int timestamp, int authority);
extern int wxe_code_issued(const AuthCertificate *child, const AuthCertificate *parent);
DISPATCH_IMPORT void *__stdcall LocalAlloc(u32, size_t);
DISPATCH_IMPORT void *__stdcall LocalFree(void *);

// Only the certificates for signing code and timestamps can be proven here.
// Everything else counts as not proven.
static int issued(ContextPointer child, ContextPointer parent) {
    AuthCertificate subject, issuer;
    Bytes bytes = {child->encoded, child->size};
    return wxe_code_certificate((Bytes){parent->encoded, parent->size}, &issuer, 0, 1) &&
           (wxe_code_certificate(bytes, &subject, 0, 0) || wxe_code_certificate(bytes, &subject, 1, 0) ||
            wxe_code_certificate(bytes, &subject, 0, 1)) &&
           wxe_code_issued(&subject, &issuer);
}

// `flags` names what to check. What is proven is taken out of it.
ContextPointer WIN(CertGetIssuerCertificateFromStore, 16)
CertGetIssuerCertificateFromStore(uintptr_t store, ContextPointer subject, ContextPointer previous, u32 *flags) {
    enum { SIGNATURE = 1, TIME = 2, REVOCATION = 4, NO_LIST = 0x10000, SELF_SIGNED = 0x80092007u };
    if (!subject || !flags || (*flags & ~7u)) {
        if (previous) CertFreeCertificateContext(previous);
        error(BAD_ARGUMENT);
        return NULL;
    }
    const CertInfo *info = subject->info;
    int root = SAME(info->issuer, info->subject);
    ContextPointer found = NULL;
    if (!root) found = CertFindCertificateInStore(store, 1, 0, 0x20007, &info->issuer, previous);
    else if (previous) CertFreeCertificateContext(previous);
    if (!root && !found) return NULL; // CRYPT_E_NOT_FOUND from the search
    if (*flags & SIGNATURE && issued(subject, root ? subject : found)) *flags &= ~SIGNATURE;
    if (*flags & TIME && !CertVerifyTimeValidity(NULL, info)) *flags &= ~TIME;
    if (*flags & REVOCATION) *flags |= NO_LIST; // These stores hold no revocation lists.
    if (root) error(SELF_SIGNED);
    return found;
}

typedef struct {
    u32 size;
    void *(__stdcall *take)(size_t);
    void (__stdcall *give)(void *);
} DecodeMemory;

int WIN(CryptDecodeObjectEx, 32)
CryptDecodeObjectEx(u32 encoding, const char *type, const u8 *data, u32 count, u32 flags, const DecodeMemory *memory,
                    void *result, u32 *size) {
    enum { ALLOCATE = 0x8000 };
    if (!(flags & ALLOCATE)) return CryptDecodeObject(encoding, type, data, count, flags, result, size);
    if (!result || !size) return error(BAD_ARGUMENT);
    flags &= ~ALLOCATE;
    *(void **)result = NULL;
    *size = 0;
    if (!CryptDecodeObject(encoding, type, data, count, flags, NULL, size)) return 0;
    int own = memory && memory->size >= sizeof *memory && memory->take;
    void *room = own ? memory->take(*size) : LocalAlloc(0x40, *size);
    if (!room) return error(NO_MEMORY);
    if (CryptDecodeObject(encoding, type, data, count, flags, room, size)) return *(void **)result = room, 1;
    u32 why = GetLastError();
    if (!own) LocalFree(room);
    else if (memory->give) memory->give(room);
    return error(why);
}
