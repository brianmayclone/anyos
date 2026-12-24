// SPDX-License-Identifier: MIT
// Authenticode as signed until 2011: SHA-1 digests, a PKCS#9 countersignature
// as the time and the Microsoft Root Authority of 1997. Windows still accepts
// such old files. Everything stays verified: file, signer, countersignature
// and both chains. The time has to lie within every certificate's validity.
// The root counts only by its pinned SHA-256 fingerprint, wherever its bytes
// come from. Files of 2006 and earlier carry a countersignature with MD5. It is
// accepted for the time alone and only up to February 2009. The code and its
// chain always need SHA-1. SHA-1 lists of revoked certificates are not
// supported, so only callers that ask for no revocation check may use this
// profile.
#pragma once

static const uint8_t sha1_oid[] = {43, 14, 3, 2, 26};
static const uint8_t rsa1_oid[] = {42, 134, 72, 134, 247, 13, 1, 1, 5};
static const uint8_t rsa1_old_oid[] = {43, 14, 3, 2, 29};
static const uint8_t data_oid[] = {42, 134, 72, 134, 247, 13, 1, 7, 1};
static const uint8_t time_oid[] = {42, 134, 72, 134, 247, 13, 1, 9, 5};
static const uint8_t counter_oid[] = {42, 134, 72, 134, 247, 13, 1, 9, 6};
static const uint8_t cab_data_oid[] = {43, 6, 1, 4, 1, 130, 55, 2, 1, 25};

static const uint8_t md5_oid[] = {42, 134, 72, 134, 247, 13, 2, 5};
enum { LAST_MD5_TIME = 20090228 };

// Digest of "tag" in place of the first byte of "data", or of "data" alone.
// Returns its size.
static uint32_t legacy_hash(int md5, const uint8_t *tag, Bytes data, uint8_t digest[20]) {
    br_sha1_context s;
    br_md5_context m;
    if (tag) ++data.p, --data.n;
    if (md5) {
        br_md5_init(&m);
        br_md5_update(&m, tag, !!tag);
        br_md5_update(&m, data.p, data.n);
        br_md5_out(&m, digest);
        return 16;
    }
    br_sha1_init(&s);
    br_sha1_update(&s, tag, !!tag);
    br_sha1_update(&s, data.p, data.n);
    br_sha1_out(&s, digest);
    return 20;
}

static int is_md5(Bytes fields) {
    Bytes id;
    return algorithm_id(fields, &id) && IS_OID(id, md5_oid);
}

static int is_sha1(Bytes fields) {
    Bytes id;
    return algorithm_id(fields, &id) && IS_OID(id, sha1_oid);
}

static int legacy_rsa(Bytes fields) {
    Bytes id;
    return algorithm_id(fields, &id) && (IS_OID(id, rsa1_oid) || IS_OID(id, rsa1_old_oid));
}

// Microsoft Code Signing PCA of 2002 and of 2000. The root signed both with
// MD5, which a forged certificate could match, so only these two are accepted.
static int legacy_authority(Bytes cert) {
    static const uint8_t pinned[2][32] = {
    {0x06, 0x47, 0xf8, 0xec, 0x37, 0xe5, 0x2b, 0xba, 0x97, 0x31, 0xba, 0x1c, 0xb2, 0x6d, 0x40, 0x2c,
     0x72, 0x09, 0x7b, 0x13, 0x19, 0x90, 0xa4, 0xb8, 0xe2, 0x36, 0x0f, 0x5f, 0x07, 0x9e, 0x5a, 0x80},
    {0x28, 0xee, 0xba, 0x16, 0xce, 0x5a, 0x28, 0xf1, 0x3b, 0xaf, 0x95, 0x8f, 0xfc, 0x48, 0x2f, 0xf6,
     0xe6, 0xce, 0xfe, 0x60, 0x73, 0xb1, 0x0e, 0xd1, 0xbc, 0x86, 0xf2, 0x4d, 0x4b, 0x30, 0x3b, 0x5d}};
    uint8_t digest[32];
    hash(cert, digest);
    return !memcmp(digest, pinned[0], 32) || !memcmp(digest, pinned[1], 32);
}

// The root's own signature is MD5. Its fingerprint replaces that check.
static int legacy_certificate(Bytes bytes, Certificate *cert, int root) {
    Bytes outer, tbs, alg, bits, wrapper, version, inner, validity, extensions;
    *cert = (Certificate){.encoded = bytes};
    if (!der(&bytes, 0x30, &outer, NULL) || bytes.n || !der(&outer, 0x30, &tbs, &cert->tbs) ||
        !der(&outer, 0x30, &alg, NULL) || (!root && !legacy_rsa(alg) && !legacy_authority(cert->encoded)) ||
        !der(&outer, 3, &bits, NULL) || outer.n || bits.n < 2 || bits.p[0] ||
        !der(&tbs, 0xa0, &wrapper, NULL) || !der(&wrapper, 2, &version, NULL) || wrapper.n ||
        version.n != 1 || version.p[0] != 2 || !serial_number(&tbs, &cert->serial) ||
        !der(&tbs, 0x30, &inner, NULL) || !equal(alg, inner) ||
        !der(&tbs, 0x30, NULL, &cert->issuer) || !der(&tbs, 0x30, &validity, NULL) ||
        !certificate_time(&validity, &cert->start) || !certificate_time(&validity, &cert->end) ||
        validity.n || !der(&tbs, 0x30, NULL, &cert->subject) ||
        !der(&tbs, 0x30, &cert->public_key, NULL) || !der(&tbs, 0xa3, &extensions, NULL) || tbs.n ||
        !der(&extensions, 0x30, &cert->extensions, NULL) || extensions.n)
        return 0;
    cert->signature = (Bytes){bits.p + 1, bits.n - 1};
    cert->algorithm = alg;
    return 1;
}

static int legacy_usage(const Certificate *cert, int timestamp, int authority) {
    static const uint8_t purposes[] = {43, 6, 1, 5, 5, 7, 3};
    Bytes extensions = cert->extensions;
    int basic = 0, key = 0, extended = 0;
    while (extensions.n) {
        Bytes ext, id, flag, value, body;
        if (!der(&extensions, 0x30, &ext, NULL) || !oid(&ext, &id))
            return 0;
        int critical = ext.n && *ext.p == 1;
        if (critical && (!der(&ext, 1, &flag, NULL) || flag.n != 1 || *flag.p != 255))
            return 0;
        if (!der(&ext, 4, &value, NULL) || ext.n)
            return 0;
        unsigned kind = id.n == 3 && id.p[0] == 85 && id.p[1] == 29 ? id.p[2] : 0;
        if (kind == 19) { // Basic constraints
            if (basic++ || !der(&value, 0x30, &body, NULL) || value.n)
                return 0;
            int ca = body.n && der(&body, 1, &flag, NULL) && flag.n == 1 && *flag.p == 255;
            // Any path length allows an authority that signs the last certificate.
            if (ca != authority || (body.n && (!authority || !der(&body, 2, &flag, NULL) || !flag.n ||
                                               (*flag.p & 128) || body.n)))
                return 0;
        } else if (kind == 15) { // keyCertSign, or digitalSignature
            uint8_t needed = authority ? 4 : 128;
            if (key++ || !der(&value, 3, &body, NULL) || value.n || body.n < 2 || *body.p > 7 ||
                !(body.p[1] & needed) || (!authority && (body.p[1] & 4)))
                return 0;
        } else if (kind == 37) {
            int found = 0;
            if (extended++ || !der(&value, 0x30, &body, NULL) || value.n)
                return 0;
            while (body.n) {
                if (!oid(&body, &id))
                    return 0;
                found |= id.n == sizeof purposes + 1 && !memcmp(id.p, purposes, sizeof purposes) &&
                         id.p[sizeof purposes] == (timestamp ? 8 : 3);
            }
            if (!found)
                return 0;
        } else if (critical || kind == 30 || kind == 33 || kind == 36 || kind == 54)
            return 0; // Unsupported mandatory extensions/constraints
    }
    return key && extended && (!authority || basic);
}

static int legacy_rsa_verify(const Certificate *cert, const uint8_t *digest, uint32_t size, Bytes signature,
                             int authority) {
    static const uint8_t md5_name[] = {8, 42, 134, 72, 134, 247, 13, 2, 5};
    br_x509_decoder_context dec;
    br_x509_decoder_init(&dec, NULL, NULL);
    br_x509_decoder_push(&dec, cert->encoded.p, cert->encoded.n);
    const br_x509_pkey *key = br_x509_decoder_get_pkey(&dec);
    uint8_t actual[20];
    // The 1997 root names no basic constraints, so `authority` 2 skips the flag.
    // Its fingerprint and that of the timestamp root are pinned, and the latter
    // has a key of 1024 bits.
    if (!key || (authority != 2 && !!br_x509_decoder_isCA(&dec) != authority) ||
        key->key_type != BR_KEYTYPE_RSA || key->key.rsa.nlen < (authority == 2 ? 128 : 256))
        return 0;
    const uint8_t *name = size == 16 ? md5_name : BR_HASH_OID_SHA1;
    // VeriSign's service signed the bare MD5 digest, without its DigestInfo.
    return (br_rsa_i31_pkcs1_vrfy(signature.p, signature.n, name, size, &key->key.rsa, actual) ||
            (size == 16 &&
             br_rsa_i31_pkcs1_vrfy(signature.p, signature.n, NULL, size, &key->key.rsa, actual))) &&
           !memcmp(digest, actual, size);
}

static int legacy_issued(const Certificate *child, const Certificate *parent, int root) {
    uint8_t digest[20];
    uint32_t size = legacy_hash(root && !legacy_rsa(child->algorithm), NULL, child->tbs, digest);
    return equal(child->issuer, parent->subject) &&
           legacy_rsa_verify(parent, digest, size, child->signature, root ? 2 : 1);
}

// The bag may repeat certificates. The first match decides.
static int legacy_find(Bytes bag, Bytes issuer, Bytes serial, Bytes subject, Certificate *out) {
    for (unsigned count = 0; bag.n; ++count) {
        Bytes encoded;
        if (count == 16 || !der(&bag, 0x30, NULL, &encoded))
            return 0;
        if (!legacy_certificate(encoded, out, 0))
            continue;
        if (subject.n ? equal(out->subject, subject) : equal(out->issuer, issuer) && equal(out->serial, serial))
            return 1;
    }
    return 0;
}

static int legacy_root(Bytes bag, Certificate *root) {
    // Microsoft Root Authority, SHA-1 A43489159A520F0D93D032CCAF37E7FE20A8B419
    static const uint8_t pinned[32] = {
        0xf3, 0x84, 0x06, 0xe5, 0x40, 0xd7, 0xa9, 0xd9, 0x0c, 0xb4, 0xa9, 0x47, 0x92, 0x99, 0x64, 0x0f,
        0xfb, 0x6d, 0xf9, 0xe2, 0x24, 0xec, 0xc7, 0xa0, 0x1c, 0x0d, 0x95, 0x58, 0xd8, 0xda, 0xd7, 0x7d};
    for (unsigned count = 0; bag.n && count < 16; ++count) {
        Bytes encoded;
        uint8_t digest[32];
        if (!der(&bag, 0x30, NULL, &encoded))
            return 0;
        hash(encoded, digest);
        if (!memcmp(digest, pinned, sizeof pinned))
            return legacy_certificate(encoded, root, 1);
    }
    return 0;
}

// Thawte Timestamping CA, SHA-1 BE36A4562FB2EE05DBB3D32323ADF445084ED656. It
// ended the chain of VeriSign's timestamps, and files do not carry it.
static const uint8_t legacy_time_root[] = {
    0x30, 0x82, 0x02, 0xa1, 0x30, 0x82, 0x02, 0x0a, 0xa0, 0x03, 0x02, 0x01, 0x02, 0x02, 0x01, 0x00, 0x30, 0x0d,
    0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x04, 0x05, 0x00, 0x30, 0x81, 0x8b, 0x31, 0x0b,
    0x30, 0x09, 0x06, 0x03, 0x55, 0x04, 0x06, 0x13, 0x02, 0x5a, 0x41, 0x31, 0x15, 0x30, 0x13, 0x06, 0x03, 0x55,
    0x04, 0x08, 0x13, 0x0c, 0x57, 0x65, 0x73, 0x74, 0x65, 0x72, 0x6e, 0x20, 0x43, 0x61, 0x70, 0x65, 0x31, 0x14,
    0x30, 0x12, 0x06, 0x03, 0x55, 0x04, 0x07, 0x13, 0x0b, 0x44, 0x75, 0x72, 0x62, 0x61, 0x6e, 0x76, 0x69, 0x6c,
    0x6c, 0x65, 0x31, 0x0f, 0x30, 0x0d, 0x06, 0x03, 0x55, 0x04, 0x0a, 0x13, 0x06, 0x54, 0x68, 0x61, 0x77, 0x74,
    0x65, 0x31, 0x1d, 0x30, 0x1b, 0x06, 0x03, 0x55, 0x04, 0x0b, 0x13, 0x14, 0x54, 0x68, 0x61, 0x77, 0x74, 0x65,
    0x20, 0x43, 0x65, 0x72, 0x74, 0x69, 0x66, 0x69, 0x63, 0x61, 0x74, 0x69, 0x6f, 0x6e, 0x31, 0x1f, 0x30, 0x1d,
    0x06, 0x03, 0x55, 0x04, 0x03, 0x13, 0x16, 0x54, 0x68, 0x61, 0x77, 0x74, 0x65, 0x20, 0x54, 0x69, 0x6d, 0x65,
    0x73, 0x74, 0x61, 0x6d, 0x70, 0x69, 0x6e, 0x67, 0x20, 0x43, 0x41, 0x30, 0x1e, 0x17, 0x0d, 0x39, 0x37, 0x30,
    0x31, 0x30, 0x31, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x5a, 0x17, 0x0d, 0x32, 0x30, 0x31, 0x32, 0x33, 0x31,
    0x32, 0x33, 0x35, 0x39, 0x35, 0x39, 0x5a, 0x30, 0x81, 0x8b, 0x31, 0x0b, 0x30, 0x09, 0x06, 0x03, 0x55, 0x04,
    0x06, 0x13, 0x02, 0x5a, 0x41, 0x31, 0x15, 0x30, 0x13, 0x06, 0x03, 0x55, 0x04, 0x08, 0x13, 0x0c, 0x57, 0x65,
    0x73, 0x74, 0x65, 0x72, 0x6e, 0x20, 0x43, 0x61, 0x70, 0x65, 0x31, 0x14, 0x30, 0x12, 0x06, 0x03, 0x55, 0x04,
    0x07, 0x13, 0x0b, 0x44, 0x75, 0x72, 0x62, 0x61, 0x6e, 0x76, 0x69, 0x6c, 0x6c, 0x65, 0x31, 0x0f, 0x30, 0x0d,
    0x06, 0x03, 0x55, 0x04, 0x0a, 0x13, 0x06, 0x54, 0x68, 0x61, 0x77, 0x74, 0x65, 0x31, 0x1d, 0x30, 0x1b, 0x06,
    0x03, 0x55, 0x04, 0x0b, 0x13, 0x14, 0x54, 0x68, 0x61, 0x77, 0x74, 0x65, 0x20, 0x43, 0x65, 0x72, 0x74, 0x69,
    0x66, 0x69, 0x63, 0x61, 0x74, 0x69, 0x6f, 0x6e, 0x31, 0x1f, 0x30, 0x1d, 0x06, 0x03, 0x55, 0x04, 0x03, 0x13,
    0x16, 0x54, 0x68, 0x61, 0x77, 0x74, 0x65, 0x20, 0x54, 0x69, 0x6d, 0x65, 0x73, 0x74, 0x61, 0x6d, 0x70, 0x69,
    0x6e, 0x67, 0x20, 0x43, 0x41, 0x30, 0x81, 0x9f, 0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d,
    0x01, 0x01, 0x01, 0x05, 0x00, 0x03, 0x81, 0x8d, 0x00, 0x30, 0x81, 0x89, 0x02, 0x81, 0x81, 0x00, 0xd6, 0x2b,
    0x58, 0x78, 0x61, 0x45, 0x86, 0x53, 0xea, 0x34, 0x7b, 0x51, 0x9c, 0xed, 0xb0, 0xe6, 0x2e, 0x18, 0x0e, 0xfe,
    0xe0, 0x5f, 0xa8, 0x27, 0xd3, 0xb4, 0xc9, 0xe0, 0x7c, 0x59, 0x4e, 0x16, 0x0e, 0x73, 0x54, 0x60, 0xc1, 0x7f,
    0xf6, 0x9f, 0x2e, 0xe9, 0x3a, 0x85, 0x24, 0x15, 0x3c, 0xdb, 0x47, 0x04, 0x63, 0xc3, 0x9e, 0xc4, 0x94, 0x1a,
    0x5a, 0xdf, 0x4c, 0x7a, 0xf3, 0xd9, 0x43, 0x1d, 0x3c, 0x10, 0x7a, 0x79, 0x25, 0xdb, 0x90, 0xfe, 0xf0, 0x51,
    0xe7, 0x30, 0xd6, 0x41, 0x00, 0xfd, 0x9f, 0x28, 0xdf, 0x79, 0xbe, 0x94, 0xbb, 0x9d, 0xb6, 0x14, 0xe3, 0x23,
    0x85, 0xd7, 0xa9, 0x41, 0xe0, 0x4c, 0xa4, 0x79, 0xb0, 0x2b, 0x1a, 0x8b, 0xf2, 0xf8, 0x3b, 0x8a, 0x3e, 0x45,
    0xac, 0x71, 0x92, 0x00, 0xb4, 0x90, 0x41, 0x98, 0xfb, 0x5f, 0xed, 0xfa, 0xb7, 0x2e, 0x8a, 0xf8, 0x88, 0x37,
    0x02, 0x03, 0x01, 0x00, 0x01, 0xa3, 0x13, 0x30, 0x11, 0x30, 0x0f, 0x06, 0x03, 0x55, 0x1d, 0x13, 0x01, 0x01,
    0xff, 0x04, 0x05, 0x30, 0x03, 0x01, 0x01, 0xff, 0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d,
    0x01, 0x01, 0x04, 0x05, 0x00, 0x03, 0x81, 0x81, 0x00, 0x67, 0xdb, 0xe2, 0xc2, 0xe6, 0x87, 0x3d, 0x40, 0x83,
    0x86, 0x37, 0x35, 0x7d, 0x1f, 0xce, 0x9a, 0xc3, 0x0c, 0x66, 0x20, 0xa8, 0xba, 0xaa, 0x04, 0x89, 0x86, 0xc2,
    0xf5, 0x10, 0x08, 0x0d, 0xbf, 0xcb, 0xa2, 0x05, 0x8a, 0xd0, 0x4d, 0x36, 0x3e, 0xf4, 0xd7, 0xef, 0x69, 0xc6,
    0x5e, 0xe4, 0xb0, 0x94, 0x6f, 0x4a, 0xb9, 0xe7, 0xde, 0x5b, 0x88, 0xb6, 0x7b, 0xdb, 0xe3, 0x27, 0xe5, 0x76,
    0xc3, 0xf0, 0x35, 0xc1, 0xcb, 0xb5, 0x27, 0x9b, 0x33, 0x79, 0xdc, 0x90, 0xa6, 0x00, 0x9e, 0x77, 0xfa, 0xfc,
    0xcd, 0x27, 0x94, 0x42, 0x16, 0x9c, 0xd3, 0x1c, 0x68, 0xec, 0xbf, 0x5c, 0xdd, 0xe5, 0xa9, 0x7b, 0x10, 0x0a,
    0x32, 0x74, 0x54, 0x13, 0x31, 0x8b, 0x85, 0x03, 0x84, 0x91, 0xb7, 0x58, 0x01, 0x30, 0x14, 0x38, 0xaf, 0x28,
    0xca, 0xfc, 0xb1, 0x50, 0x19, 0x19, 0x09, 0xac, 0x89, 0x49, 0xd3,
};

// One SignerInfo over content. Only a countersignature (time) may use MD5. Its attributes are signed
// as a SET, whose tag replaces the implicit one.
static int legacy_signer(Bytes record, Bytes content, Bytes type, Bytes bag,
                         Signer *signer, Certificate *cert, Bytes *time) {
    Bytes copy = record, fields, encoded, id, values, value;
    uint8_t digest[20];
    if (!signer_info(&copy, signer) || copy.n)
        return 0;
    int md5 = time && is_md5(signer->digest);
    uint32_t size = legacy_hash(md5, NULL, content, digest);
    if (!(md5 || is_sha1(signer->digest)) || !signer->attributes.n ||
        !algorithm_id(signer->encryption, &id) || !(IS_OID(id, rsa_oid) || IS_OID(id, rsa1_oid)) ||
        !der(&record, 0x30, &fields, NULL) || !der(&fields, 2, NULL, NULL) ||
        !der(&fields, 0x30, NULL, NULL) || !der(&fields, 0x30, NULL, NULL) ||
        !der(&fields, 0xa0, NULL, &encoded))
        return 0;
    int types = 0, digests = 0, times = 0;
    for (Bytes list = signer->attributes; list.n;) {
        if (!attribute(&list, &id, &values))
            return 0;
        if (IS_OID(id, type_oid)) {
            if (types++ || !oid(&values, &value) || values.n || !equal(value, type))
                return 0;
        } else if (IS_OID(id, digest_oid)) {
            if (digests++ || !der(&values, 4, &value, NULL) || values.n || value.n != size ||
                memcmp(value.p, digest, size))
                return 0;
        } else if (IS_OID(id, time_oid)) {
            if (times++ || !der(&values, 0x17, &value, NULL) || values.n)
                return 0;
            if (time)
                *time = value;
        }
    }
    static const uint8_t set = 0x31;
    legacy_hash(md5, &set, encoded, digest);
    return types && digests && (!time || times) &&
           legacy_find(bag, signer->issuer, signer->serial, (Bytes){0}, cert) &&
           legacy_rsa_verify(cert, digest, size, signer->hash, 0);
}

static int legacy_chain(const Certificate *leaf, Certificate *issuer, const Certificate *root,
                        Bytes bag, AuthTime at, int timestamp) {
    return legacy_find(bag, (Bytes){0}, (Bytes){0}, leaf->issuer, issuer) &&
           valid_at(leaf, at) && valid_at(issuer, at) && valid_at(root, at) &&
           legacy_usage(leaf, timestamp, 0) && legacy_usage(issuer, timestamp, 1) &&
           legacy_issued(leaf, issuer, 0) && legacy_issued(issuer, root, 1);
}

static uint32_t legacy_message(Bytes input, const uint8_t digest[20], const AuthStore *store, int image) {
    Bytes outer, id, wrapper, fields, version, algorithms, alg, content, type, bag, signers, signer;
    if (!der(&input, 0x30, &outer, NULL) || input.n > 7 || !oid(&outer, &id) || !IS_OID(id, signed_oid) ||
        !der(&outer, 0xa0, &wrapper, NULL) || outer.n || !der(&wrapper, 0x30, &fields, NULL) || wrapper.n ||
        !der(&fields, 2, &version, NULL) || version.n != 1 || version.p[0] != 1 ||
        !der(&fields, 0x31, &algorithms, NULL) || !der(&algorithms, 0x30, &alg, NULL) || algorithms.n ||
        !is_sha1(alg) || !der(&fields, 0x30, &content, NULL) || !oid(&content, &type) ||
        !IS_OID(type, indirect_oid) || !der(&content, 0xa0, &wrapper, NULL) || content.n ||
        !der(&wrapper, 0x30, &content, NULL) || wrapper.n || !der(&fields, 0xa0, &bag, NULL) ||
        !der(&fields, 0x31, &signers, NULL) || fields.n || !der(&signers, 0x30, NULL, &signer) || signers.n)
        return AUTH_BAD_MESSAGE;
    for (uint32_t i = 0; i < input.n; i++)
        if (input.p[i])
            return AUTH_BAD_MESSAGE;
    Bytes parts = content, object, block, expected;
    if (!der(&parts, 0x30, &object, NULL) || !oid(&object, &id) ||
        !(image ? IS_OID(id, image_oid) : IS_OID(id, cab_data_oid) || IS_OID(id, cabinet_oid)) ||
        !der(&parts, 0x30, &block, NULL) || parts.n || !der(&block, 0x30, &alg, NULL) || !is_sha1(alg) ||
        !der(&block, 4, &expected, NULL) || expected.n != 20 || block.n)
        return AUTH_BAD_MESSAGE;
    Signer info, counter;
    Certificate leaf, issuer, time_leaf, time_issuer, root, time_root;
    if (memcmp(expected.p, digest, 20) || !legacy_signer(signer, content, type, bag, &info, &leaf, NULL))
        return AUTH_BAD_DIGEST;

    Bytes values = {0}, text = {0};
    AuthTime at;
    for (Bytes list = info.unauthenticated; list.n;) {
        Bytes found;
        if (!attribute(&list, &id, &found))
            return AUTH_BAD_MESSAGE;
        if (!IS_OID(id, counter_oid))
            continue;
        if (values.n)
            return AUTH_BAD_TIMESTAMP;
        values = found;
    }
    if (!values.n || !legacy_signer(values, info.hash, (Bytes){data_oid, sizeof data_oid}, bag,
                                    &counter, &time_leaf, &text) ||
        !parse_time(text, 1, 0, &at) || before(store->now, at) ||
        (is_md5(counter.digest) && at.date > LAST_MD5_TIME))
        return AUTH_BAD_TIMESTAMP;
    if (!legacy_root(bag, &root))
        return AUTH_UNTRUSTED_ROOT;
    if (!legacy_certificate((Bytes){legacy_time_root, sizeof legacy_time_root}, &time_root, 1) ||
        (!legacy_chain(&time_leaf, &time_issuer, &root, bag, at, 1) &&
         !legacy_chain(&time_leaf, &time_issuer, &time_root, bag, at, 1)))
        return AUTH_BAD_TIMESTAMP;
    if (!legacy_chain(&leaf, &issuer, &root, bag, at, 0))
        return AUTH_BAD_CHAIN;
    const Certificate *chain[] = {&leaf, &issuer, &root};
    return store->record && !store->record(store->context, chain, &info, at, 0) ? AUTH_NO_MEMORY : 0;
}
