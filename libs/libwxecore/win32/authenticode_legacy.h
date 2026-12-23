// SPDX-License-Identifier: MIT
// Authenticode as signed until 2011: SHA-1 digests, a PKCS#9 countersignature
// as the time and the Microsoft Root Authority of 1997. Windows still accepts
// such old files. Everything stays verified: file, signer, countersignature
// and both chains. The time has to lie within every certificate's validity.
// The root counts only by its pinned SHA-256 fingerprint, wherever its bytes
// come from. SHA-1 lists of revoked certificates are not supported, so only
// callers that ask for no revocation check may use this profile.
#pragma once

static const uint8_t sha1_oid[] = {43, 14, 3, 2, 26};
static const uint8_t rsa1_oid[] = {42, 134, 72, 134, 247, 13, 1, 1, 5};
static const uint8_t rsa1_old_oid[] = {43, 14, 3, 2, 29};
static const uint8_t data_oid[] = {42, 134, 72, 134, 247, 13, 1, 7, 1};
static const uint8_t time_oid[] = {42, 134, 72, 134, 247, 13, 1, 9, 5};
static const uint8_t counter_oid[] = {42, 134, 72, 134, 247, 13, 1, 9, 6};
static const uint8_t cab_data_oid[] = {43, 6, 1, 4, 1, 130, 55, 2, 1, 25};

static void sha1(Bytes data, uint8_t digest[20]) {
    br_sha1_context ctx;
    br_sha1_init(&ctx);
    br_sha1_update(&ctx, data.p, data.n);
    br_sha1_out(&ctx, digest);
}

static int is_sha1(Bytes fields) {
    Bytes id;
    return algorithm_id(fields, &id) && IS_OID(id, sha1_oid);
}

static int legacy_rsa(Bytes fields) {
    Bytes id;
    return algorithm_id(fields, &id) && (IS_OID(id, rsa1_oid) || IS_OID(id, rsa1_old_oid));
}

// The root's own signature is MD5. Its fingerprint replaces that check.
static int legacy_certificate(Bytes bytes, Certificate *cert, int root) {
    Bytes outer, tbs, alg, bits, wrapper, version, inner, validity, extensions;
    *cert = (Certificate){.encoded = bytes};
    if (!der(&bytes, 0x30, &outer, NULL) || bytes.n || !der(&outer, 0x30, &tbs, &cert->tbs) ||
        !der(&outer, 0x30, &alg, NULL) || (!root && !legacy_rsa(alg)) ||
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
            if (ca != authority || body.n)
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

static int legacy_rsa_verify(const Certificate *cert, const uint8_t digest[20], Bytes signature, int authority) {
    br_x509_decoder_context dec;
    br_x509_decoder_init(&dec, NULL, NULL);
    br_x509_decoder_push(&dec, cert->encoded.p, cert->encoded.n);
    const br_x509_pkey *key = br_x509_decoder_get_pkey(&dec);
    uint8_t actual[20];
    // The 1997 root names no basic constraints, so `authority` 2 skips the flag.
    return key && (authority == 2 || !!br_x509_decoder_isCA(&dec) == authority) &&
           key->key_type == BR_KEYTYPE_RSA && key->key.rsa.nlen >= 256 &&
           br_rsa_i31_pkcs1_vrfy(signature.p, signature.n, BR_HASH_OID_SHA1, 20, &key->key.rsa, actual) &&
           !memcmp(digest, actual, 20);
}

static int legacy_issued(const Certificate *child, const Certificate *parent, int root) {
    uint8_t digest[20];
    sha1(child->tbs, digest);
    return equal(child->issuer, parent->subject) &&
           legacy_rsa_verify(parent, digest, child->signature, root ? 2 : 1);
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

// One SignerInfo over content with a known digest. Its attributes are signed
// as a SET, whose tag replaces the implicit one.
static int legacy_signer(Bytes record, const uint8_t content[20], Bytes type, Bytes bag,
                         Signer *signer, Certificate *cert, Bytes *time) {
    Bytes copy = record, fields, encoded, id, values, value;
    if (!signer_info(&copy, signer) || copy.n || !is_sha1(signer->digest) || !signer->attributes.n ||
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
            if (digests++ || !der(&values, 4, &value, NULL) || values.n || value.n != 20 ||
                memcmp(value.p, content, 20))
                return 0;
        } else if (IS_OID(id, time_oid)) {
            if (times++ || !der(&values, 0x17, &value, NULL) || values.n)
                return 0;
            if (time)
                *time = value;
        }
    }
    static const uint8_t set = 0x31;
    uint8_t digest[20];
    br_sha1_context ctx;
    br_sha1_init(&ctx);
    br_sha1_update(&ctx, &set, 1);
    br_sha1_update(&ctx, encoded.p + 1, encoded.n - 1);
    br_sha1_out(&ctx, digest);
    return types && digests && (!time || times) &&
           legacy_find(bag, signer->issuer, signer->serial, (Bytes){0}, cert) &&
           legacy_rsa_verify(cert, digest, signer->hash, 0);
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
    uint8_t actual[20];
    sha1(content, actual);
    Signer info, counter;
    Certificate leaf, issuer, time_leaf, time_issuer, root;
    if (memcmp(expected.p, digest, 20) || !legacy_signer(signer, actual, type, bag, &info, &leaf, NULL))
        return AUTH_BAD_DIGEST;

    Bytes values = {0}, text = {0};
    AuthTime at;
    sha1(info.hash, actual);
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
    if (!values.n || !legacy_signer(values, actual, (Bytes){data_oid, sizeof data_oid}, bag,
                                    &counter, &time_leaf, &text) ||
        !parse_time(text, 1, 0, &at) || before(store->now, at))
        return AUTH_BAD_TIMESTAMP;
    if (!legacy_root(bag, &root))
        return AUTH_UNTRUSTED_ROOT;
    if (!legacy_chain(&time_leaf, &time_issuer, &root, bag, at, 1))
        return AUTH_BAD_TIMESTAMP;
    if (!legacy_chain(&leaf, &issuer, &root, bag, at, 0))
        return AUTH_BAD_CHAIN;
    const Certificate *chain[] = {&leaf, &issuer, &root};
    return store->record && !store->record(store->context, chain, &info, at, 0) ? AUTH_NO_MEMORY : 0;
}
