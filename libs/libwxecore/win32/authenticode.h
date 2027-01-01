// SPDX-License-Identifier: MIT
// Authenticode integrity checks. A valid signature does not establish trust.
#pragma once
#include "signed_data.h"

enum {
    AUTH_BAD_DIGEST = 0x80096010u,
    AUTH_NO_SIGNATURE = 0x800b0100u,
    AUTH_BAD_MESSAGE = 0x8009200du,
    AUTH_UNSUPPORTED = 0x800b0003u,
    AUTH_BAD_TIMESTAMP = 0x80096005u,
    AUTH_UNTRUSTED_ROOT = 0x800b0109u,
    AUTH_BAD_CHAIN = 0x800b010au,
    AUTH_REVOKED = 0x800b010cu,
    AUTH_OFFLINE = 0x80092013u,
    AUTH_NOT_READABLE = 0x8007001eu,
    AUTH_NO_MEMORY = 0x8007000eu,
};

// Sequential reads, including the header. The caller retains the file and
// must report failure on EOF before the requested length.
typedef int (*AuthRead)(void *file, void *target, uint32_t length);
typedef struct {
    uint32_t date, clock; // UTC YYYYMMDD and hhmmss
} AuthTime;
// The answers of several revocation lists together. A list that is missing or
// too old never hides that another one names a certificate as revoked.
static inline uint32_t auth_both(uint32_t first, uint32_t second) {
    if (first == (uint32_t)AUTH_REVOKED || second == (uint32_t)AUTH_REVOKED)
        return AUTH_REVOKED;
    return first ? first : second;
}
typedef struct {
    Bytes encoded, tbs, signature, issuer, subject, serial, extensions, key_id, authority_id;
    Bytes algorithm, public_key;
    AuthTime start, end;
} AuthCertificate;
// Which signature of a file counts: the first one, 0, or one that it carries.
typedef struct {
    uint32_t index;
    int only;         // else the others may answer for it
    uint32_t others;  // out: number of signatures beside the first one
    uint32_t checked; // out: the one that was accepted
} AuthChoice;
// Signer, one or two authorities and the root. A shorter chain ends with NULL.
enum { AUTH_CHAIN = 4 };
// The kind of root: Microsoft's of 2010 and before, that of 2011, or another one.
enum { AUTH_MICROSOFT, AUTH_MICROSOFT_2011, AUTH_VENDOR };
typedef struct {
    Bytes root;
    AuthTime now;
    Bytes root_crl, signing_crl, timestamp_crl;
    // Called only on success, before the input buffers are released.
    int (*record)(void *, const AuthCertificate *const [AUTH_CHAIN], const Signer *, AuthTime, int root_kind);
    void *context;
    Bytes root2011, root2011_crl, signing2011_crl;
    // Accept the profiles of authenticode_legacy.h and authenticode_vendor.h.
    // They have no revocation check, so set this only for a caller that asked
    // for none.
    int legacy;
    // For a caller that wants one: what the list of ISSUER says about SUBJECT.
    // Accepts the profile of authenticode_vendor.h, but not a revoked chain.
    uint32_t (*revoked)(const AuthCertificate *issuer, const AuthCertificate *subject);
    // Lists of the code signing authorities of 2024: Microsoft Code Signing
    // below root2011, Microsoft Windows Code Signing below root.
    Bytes signing2024_crl[2];
    // Certificates in which authenticode_vendor.h may find its pinned roots,
    // by index until an empty one. NULL leaves only those in the file.
    Bytes (*anchor)(uint32_t index);
    // Identifiers of which the signer's certificate must name one as its
    // purpose, up to an empty one. NULL asks for none beyond signing code.
    const Bytes *purposes;
    // For WINTRUST_SIGNATURE_SETTINGS, NULL without them
    AuthChoice *choice;
    // Last list of the time stamp authority that ended in 2025. The one of today
    // has the same name and another key, so each list counts only for its own.
    Bytes timestamp2010_crl;
} AuthStore;
// SHA-256 values that the signature of an MSIX package covers.
typedef struct {
    uint8_t contents[32];  // all records of the archive before the signature
    uint8_t directory[32]; // the central directory as it was without the signature
    uint8_t types[32], blocks[32]; // [Content_Types].xml and AppxBlockMap.xml
    uint8_t integrity[32]; // AppxMetadata/CodeIntegrity.cat
    int has_integrity;
} AuthPackage;
int wxe_catalog_v2(Bytes fields, Bytes *attrs, Bytes *members);
uint32_t auth_file(void *file, AuthRead read, uint32_t size, const AuthStore *store);
// SIGNATURE is AppxSignature.p7x after its four byte mark. DIGESTS stays empty
// unless the signature and its chain are valid. The caller compares them with
// the package, and the publisher in the manifest with the signer.
uint32_t auth_package(Bytes signature, const AuthStore *store, AuthPackage *digests);
