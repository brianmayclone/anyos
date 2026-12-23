// SPDX-License-Identifier: MIT
// Signature check of one signer of a decoded message with a given
// certificate. It says nothing about whether that certificate is trusted.
enum {
    SIGNER_NOT_FOUND = 0x8009100eu,
    HASH_VALUE = 0x80091007u,
    BAD_ALGORITHM = 0x80090008u,
    BAD_SIGNATURE = 0x80090006u,
};

static u32 message_hash(Bytes algorithm_fields, const br_hash_class **kind, const u8 **name) {
    static const struct { u8 n, id[9]; const br_hash_class *kind; const u8 *name; } known[] = {
        {5, {43, 14, 3, 2, 26}, &br_sha1_vtable, BR_HASH_OID_SHA1},
        {9, {96, 134, 72, 1, 101, 3, 4, 2, 1}, &br_sha256_vtable, BR_HASH_OID_SHA256},
        {9, {96, 134, 72, 1, 101, 3, 4, 2, 2}, &br_sha384_vtable, BR_HASH_OID_SHA384},
        {9, {96, 134, 72, 1, 101, 3, 4, 2, 3}, &br_sha512_vtable, BR_HASH_OID_SHA512}};
    Bytes id;
    if (!oid(&algorithm_fields, &id)) return BAD_MSG;
    for (u32 i = 0; i < sizeof known / sizeof *known; ++i)
        if (equals_oid(id, known[i].id, known[i].n)) {
            *kind = known[i].kind;
            *name = known[i].name;
            return 0;
        }
    return BAD_ALGORITHM;
}

static int same_bytes(Bytes a, Bytes b) { return a.n == b.n && !__builtin_memcmp(a.p, b.p, a.n); }

// The signed attributes must name the content's type and digest.
static u32 message_attributes(const SignedData *info, Bytes list, const u8 *expected, u32 size) {
    static const u8 type[] = {42, 134, 72, 134, 247, 13, 1, 9, 3}, hash[] = {42, 134, 72, 134, 247, 13, 1, 9, 4};
    int types = 0, hashes = 0;
    while (list.n) {
        Bytes id, values, value;
        if (!attribute(&list, &id, &values)) return BAD_MSG;
        if (equals_oid(id, type, sizeof type)) {
            if (types++ || !oid(&values, &value) || values.n || !same_bytes(value, info->content_id)) return BAD_MSG;
        } else if (equals_oid(id, hash, sizeof hash)) {
            if (hashes++ || !der(&values, 4, &value, NULL) || values.n) return BAD_MSG;
            if (!same_bytes(value, (Bytes){expected, size})) return HASH_VALUE;
        }
    }
    return types && hashes ? 0 : BAD_MSG;
}

static u32 verify_signer(const SignedData *info, u32 index, Bytes certificate) {
    if (index >= info->signer_count) return BAD_INDEX;
    Bytes list = info->signers;
    Signer signer;
    for (u32 i = 0; i <= index; ++i)
        if (!signer_info(&list, &signer)) return BAD_MSG;
    AuthCertificate cert;
    if (!certificate_metadata(certificate, &cert)) return BAD_ARGUMENT;
    if (!same_bytes(cert.issuer, signer.issuer) || !same_bytes(cert.serial, signer.serial)) return SIGNER_NOT_FOUND;
    Bytes wrapped = info->content, inner, content;
    if (!der(&wrapped, 0xa0, &inner, NULL) || !der(&inner, 4, &content, NULL)) return 50; // Detached content
    const br_hash_class *kind;
    const u8 *name;
    u32 status = message_hash(signer.digest, &kind, &name);
    if (status) return status;
    u8 expected[64], actual[64];
    u32 size = digest(kind, content, expected);
    if (signer.attributes.n) {
        if ((status = message_attributes(info, signer.attributes, expected, size))) return status;
        // They are signed as a SET, not with the implicit tag of the message.
        u8 head[8];
        br_hash_compat_context c;
        kind->init(&c.vtable);
        kind->update(&c.vtable, head, der_head(head, 0x31, signer.attributes.n) - head);
        kind->update(&c.vtable, signer.attributes.p, signer.attributes.n);
        kind->out(&c.vtable, expected);
    }
    br_x509_decoder_context *decoder = malloc(sizeof *decoder);
    if (!decoder) return NO_MEMORY;
    br_x509_decoder_init(decoder, NULL, NULL);
    br_x509_decoder_push(decoder, certificate.p, certificate.n);
    const br_x509_pkey *key = br_x509_decoder_get_pkey(decoder);
    static const u8 rsa[] = {42, 134, 72, 134, 247, 13, 1, 1}, pss[] = {42, 134, 72, 134, 247, 13, 1, 1, 10};
    Bytes method = signer.encryption, id = {0};
    oid(&method, &id);
    if (!key) status = BAD_ARGUMENT;
    else if (key->key_type == BR_KEYTYPE_RSA && id.n == 9 && !__builtin_memcmp(id.p, rsa, sizeof rsa) &&
             !equals_oid(id, pss, sizeof pss))
        status = br_rsa_i31_pkcs1_vrfy(signer.hash.p, signer.hash.n, name, size, &key->key.rsa, actual) &&
                 !__builtin_memcmp(actual, expected, size) ? 0 : BAD_SIGNATURE;
    else if (key->key_type == BR_KEYTYPE_EC)
        status = br_ecdsa_i31_vrfy_asn1(&br_ec_prime_i31, expected, size, &key->key.ec, signer.hash.p, signer.hash.n)
                 ? 0 : BAD_SIGNATURE;
    else status = BAD_ALGORITHM;
    free(decoder);
    return status;
}

typedef struct {
    u32 size;
    uintptr_t provider;
    u32 signer, kind;
    const void *key;
} VerifySigner;

int WIN(CryptMsgControl, 16) CryptMsgControl(uintptr_t handle, u32 flags, u32 control, const void *input) {
    if (!input) return error(BAD_ARGUMENT);
    if (flags || (control != 1 && control != 19)) return error(50);
    Object *obj = acquire(handle, 0, 0);
    if (!obj) return error(INVALID_HANDLE);
    u32 status = BAD_MSG;
    if (__atomic_load_n(&obj->ready, __ATOMIC_ACQUIRE) == 1) {
        if (control == 19) { // CMSG_CTRL_VERIFY_SIGNATURE_EX with a certificate context
            const VerifySigner *v = input;
            const WxeCertContext *c = v->key;
            if (v->size != sizeof *v || !c) status = BAD_ARGUMENT;
            else if (v->kind != 2) status = 50;
            else status = verify_signer(&obj->parsed, v->signer, (Bytes){c->encoded, c->size});
        } else { // CMSG_CTRL_VERIFY_SIGNATURE: the message must hold the certificate of this CERT_INFO
            const CertInfo *want = input;
            Bytes list = obj->parsed.certificates, encoded, key, bits;
            status = 50;
            while (list.n) {
                AuthCertificate cert;
                if (!der(&list, 0x30, NULL, &encoded)) {
                    if (!der(&list, list.p[0], NULL, NULL)) break;
                    continue;
                }
                if (!certificate_metadata(encoded, &cert)) continue;
                key = cert.public_key;
                if (!same_bytes(cert.issuer, (Bytes){want->issuer.data, want->issuer.count}) ||
                    !algorithm(&key, NULL) || !der(&key, 3, &bits, NULL) || !bits.n ||
                    !same_bytes((Bytes){bits.p + 1, bits.n - 1}, (Bytes){want->bits.bytes.data, want->bits.bytes.count}))
                    continue;
                for (u32 i = 0; i < obj->parsed.signer_count; ++i)
                    if ((status = verify_signer(&obj->parsed, i, encoded)) != (u32)SIGNER_NOT_FOUND) break;
                break;
            }
        }
    }
    drop(obj);
    return status ? error(status) : 1;
}
