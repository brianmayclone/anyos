// SPDX-License-Identifier: MIT
// Authenticode of other vendors than Microsoft: SHA-256 digests, a chain of
// signer, authority and one of the pinned public roots, and as the time either
// a PKCS#9 countersignature or an RFC 3161 token. Everything is verified: file,
// signer, time and both chains. Without a time the chain has to be valid today.
// A root counts only by its pinned SHA-256 fingerprint, wherever its bytes come
// from. A caller that wants a revocation check gives a function for it. As by
// default on Windows, a list that cannot be loaded is no error.
#pragma once

static const uint8_t vendor_roots[][32] = {
    // DigiCert Trusted Root G4
    {0x55, 0x2f, 0x7b, 0xdc, 0xf1, 0xa7, 0xaf, 0x9e, 0x6c, 0xe6, 0x72, 0x01, 0x7f, 0x4f, 0x12, 0xab,
     0xf7, 0x72, 0x40, 0xc7, 0x8e, 0x76, 0x1a, 0xc2, 0x03, 0xd1, 0xd9, 0xd2, 0x0a, 0xc8, 0x99, 0x88},
    // USERTrust RSA Certification Authority
    {0xe7, 0x93, 0xc9, 0xb0, 0x2f, 0xd8, 0xaa, 0x13, 0xe2, 0x1c, 0x31, 0x22, 0x8a, 0xcc, 0xb0, 0x81,
     0x19, 0x64, 0x3b, 0x74, 0x9c, 0x89, 0x89, 0x64, 0xb1, 0x74, 0x6d, 0x46, 0xc3, 0xd4, 0xcb, 0xd2},
    // GlobalSign Root CA - R3
    {0xcb, 0xb5, 0x22, 0xd7, 0xb7, 0xf1, 0x27, 0xad, 0x6a, 0x01, 0x13, 0x86, 0x5b, 0xdf, 0x1c, 0xd4,
     0x10, 0x2e, 0x7d, 0x07, 0x59, 0xaf, 0x63, 0x5a, 0x7c, 0xf4, 0x72, 0x0d, 0xc9, 0x63, 0xc5, 0x3b},
    // GlobalSign Root CA - R6
    {0x2c, 0xab, 0xea, 0xfe, 0x37, 0xd0, 0x6c, 0xa2, 0x2a, 0xba, 0x73, 0x91, 0xc0, 0x03, 0x3d, 0x25,
     0x98, 0x29, 0x52, 0xc4, 0x53, 0x64, 0x73, 0x49, 0x76, 0x3a, 0x3a, 0xb5, 0xad, 0x6c, 0xcf, 0x69},
};

static int vendor_root_certificate(Bytes encoded, Bytes subject, Certificate *root) {
    uint8_t digest[32];
    if (!encoded.n || !certificate(encoded, root) || !equal(root->subject, subject))
        return 0;
    hash(encoded, digest);
    for (unsigned i = 0; i < sizeof vendor_roots / sizeof *vendor_roots; i++)
        if (!memcmp(digest, vendor_roots[i], sizeof digest))
            return verify_authority(root, root->tbs, root->algorithm, root->signature);
    return 0;
}

// Files rarely carry the root itself, so the list of the system has it, too.
static int vendor_root(Bytes bag, Bytes subject, const AuthStore *store, Certificate *root) {
    Bytes encoded;
    while (bag.n) {
        if (!der(&bag, 0x30, NULL, &encoded))
            break; // The attribute certificate of a time token
        if (vendor_root_certificate(encoded, subject, root))
            return 1;
    }
    for (uint32_t i = 0; store->anchor && (encoded = store->anchor(i)).n; i++)
        if (vendor_root_certificate(encoded, subject, root))
            return 1;
    return 0;
}

static int vendor_issued(const Certificate *child, const Certificate *parent) {
    return equal(child->issuer, parent->subject) &&
           verify_authority(parent, child->tbs, child->algorithm, child->signature);
}

// 0, or the reason why the chain does not hold. An authority with two keys
// appears twice, so every certificate with the right name gets its try.
static uint32_t vendor_chain(Bytes leaf, Bytes bag, const AuthStore *store, AuthTime at,
                             int timestamp, Certificate chain[3]) {
    if (!certificate(leaf, &chain[0]) || !valid_at(&chain[0], at) || !legacy_usage(&chain[0], timestamp, 0))
        return AUTH_BAD_CHAIN;
    uint32_t status = AUTH_BAD_CHAIN;
    for (Bytes rest = bag, encoded; rest.n && der(&rest, 0x30, NULL, &encoded);) {
        if (!certificate(encoded, &chain[1]) || !valid_at(&chain[1], at) ||
            !legacy_usage(&chain[1], timestamp, 1) || !vendor_issued(&chain[0], &chain[1]))
            continue;
        if (!vendor_root(bag, chain[1].issuer, store, &chain[2]))
            status = AUTH_UNTRUSTED_ROOT;
        else if (valid_at(&chain[2], at) && vendor_issued(&chain[1], &chain[2]))
            return 0;
    }
    return status;
}

// A countersignature signs the signer's signature as plain data. It is a
// SignerInfo, whose certificates lie in the bag of the file.
static int vendor_counter(Bytes record, const Message *msg, Message *counter, Bytes *time) {
    Bytes copy = record, fields, list, id, values;
    counter->content = msg->signer.hash;
    counter->content_id = (Bytes){data_oid, sizeof data_oid};
    counter->certificates = msg->certificates;
    counter->several = 1;
    if (!signer_info(&copy, &counter->signer) || copy.n || !is_sha256(counter->signer.digest) ||
        !algorithm_id(counter->signer.encryption, &id) || !(IS_OID(id, rsa_oid) || IS_OID(id, rsa256_oid)) ||
        !der(&record, 0x30, &fields, NULL) || !der(&fields, 2, NULL, NULL) || !der(&fields, 0x30, NULL, NULL) ||
        !der(&fields, 0x30, NULL, NULL) || !der(&fields, 0xa0, NULL, &counter->signed_attributes) ||
        !find_leaf(counter, 0) || !verify_signature(counter))
        return 0;
    for (list = counter->signer.attributes; list.n;) {
        if (!attribute(&list, &id, &values))
            return 0;
        if (IS_OID(id, time_oid) && (time->n || !der(&values, 0x17, time, NULL) || values.n))
            return 0;
    }
    return time->n != 0;
}

// The time of the signature, and the message that proves it. A signature
// without any has to hold today.
static int vendor_time(const Message *msg, const AuthStore *store, Message *proof, AuthTime *at) {
    Bytes counter = {0}, text = {0}, id, values;
    int token = 0;
    for (Bytes list = msg->signer.unauthenticated; list.n;) {
        if (!attribute(&list, &id, &values))
            return 0;
        if (IS_OID(id, counter_oid)) {
            if (counter.n)
                return 0;
            counter = values;
        }
        token |= IS_OID(id, timestamp_oid);
    }
    *at = store->now;
    if (!counter.n && !token)
        return 1;
    proof->several = 1;
    return (counter.n ? vendor_counter(counter, msg, proof, &text) && parse_time(text, 1, 0, at)
                      : timestamp_token(msg, proof, &text) && parse_time(text, 0, 1, at)) &&
           !before(store->now, *at);
}

static uint32_t vendor_message(Bytes signature, const uint8_t digest[32], const AuthStore *store,
                               enum FileKind kind) {
    Message msg = {.several = 1}, proof = {0};
    if ((kind != PE_FILE && kind != MSI_FILE && kind != CAB_FILE) || !message(signature, &msg, INDIRECT_DATA))
        return AUTH_BAD_MESSAGE;
    uint32_t status = file_digest(msg.content, digest, kind);
    if (status)
        return status;
    if (!verify_signature(&msg))
        return AUTH_BAD_DIGEST;
    AuthTime at;
    Certificate chain[3], timer[3];
    if (!vendor_time(&msg, store, &proof, &at) ||
        (proof.leaf.n && vendor_chain(proof.leaf, proof.certificates, store, at, 1, timer)))
        return AUTH_BAD_TIMESTAMP;
    status = vendor_chain(msg.leaf, msg.certificates, store, at, 0, chain);
    if (status)
        return status;
    for (int i = 0; store->revoked && i < 2; i++)
        if (store->revoked(&chain[i + 1], &chain[i]) == (uint32_t)AUTH_REVOKED ||
            (proof.leaf.n && store->revoked(&timer[i + 1], &timer[i]) == (uint32_t)AUTH_REVOKED))
            return AUTH_REVOKED;
    const Certificate *found[] = {&chain[0], &chain[1], &chain[2]};
    return store->record && !store->record(store->context, found, &msg.signer, at, 0) ? AUTH_NO_MEMORY : 0;
}
