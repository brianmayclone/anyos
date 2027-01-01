// SPDX-License-Identifier: MIT
// Authenticode integrity for PE images, single-volume MSCF cabinets, installer databases and catalogs. Accept only the
// supported digest/signature suites. Never infer trust from embedded bytes.
#include "authenticode.h"
#include <bearssl.h>

extern void *malloc(size_t);
extern void free(void *);

static const uint8_t signed_oid[] = {42, 134, 72, 134, 247, 13, 1, 7, 2};
static const uint8_t ctl_oid[] = {43, 6, 1, 4, 1, 130, 55, 10, 1};
static const uint8_t catalog_oid[] = {43, 6, 1, 4, 1, 130, 55, 12, 1, 1};
static const uint8_t catalog_v2_oid[] = {43, 6, 1, 4, 1, 130, 55, 12, 1, 3};
static const uint8_t indirect_oid[] = {43, 6, 1, 4, 1, 130, 55, 2, 1, 4};
static const uint8_t cabinet_oid[] = {43, 6, 1, 4, 1, 130, 55, 2, 1, 28};
static const uint8_t installer_oid[] = {43, 6, 1, 4, 1, 130, 55, 2, 1, 30};
static const uint8_t image_oid[] = {43, 6, 1, 4, 1, 130, 55, 2, 1, 15};
static const uint8_t sha256_oid[] = {96, 134, 72, 1, 101, 3, 4, 2, 1};
static const uint8_t rsa_oid[] = {42, 134, 72, 134, 247, 13, 1, 1, 1};
static const uint8_t rsa256_oid[] = {42, 134, 72, 134, 247, 13, 1, 1, 11};
static const uint8_t rsa384_oid[] = {42, 134, 72, 134, 247, 13, 1, 1, 12};
static const uint8_t type_oid[] = {42, 134, 72, 134, 247, 13, 1, 9, 3};
static const uint8_t digest_oid[] = {42, 134, 72, 134, 247, 13, 1, 9, 4};
static const uint8_t timestamp_oid[] = {43, 6, 1, 4, 1, 130, 55, 3, 3, 1};
static const uint8_t tstinfo_oid[] = {42, 134, 72, 134, 247, 13, 1, 9, 16, 1, 4};
static const uint8_t ess_v2_oid[] = {42, 134, 72, 134, 247, 13, 1, 9, 16, 2, 47};
#define IS_OID(id, expect) equals_oid((id), (expect), sizeof(expect))

typedef struct {
    Bytes content, content_id, signed_attributes, certificates, leaf, issuer;
    Signer signer;
    int several; // Any certificates beside the signer's, which the caller looks up
} Message;

static int equal(Bytes a, Bytes b) {
    return a.n == b.n && !memcmp(a.p, b.p, a.n);
}

static void hash(Bytes data, uint8_t digest[32]) {
    br_sha256_context ctx;
    br_sha256_init(&ctx);
    br_sha256_update(&ctx, data.p, data.n);
    br_sha256_out(&ctx, digest);
}

static void hash_implicit(Bytes encoded, uint8_t tag, uint8_t digest[32]) {
    br_sha256_context ctx;
    br_sha256_init(&ctx);
    br_sha256_update(&ctx, &tag, 1);
    br_sha256_update(&ctx, encoded.p + 1, encoded.n - 1);
    br_sha256_out(&ctx, digest);
}

static int algorithm_id(Bytes fields, Bytes *id) {
    Bytes param;
    return oid(&fields, id) &&
           (!fields.n || (der(&fields, 5, &param, NULL) && !param.n && !fields.n));
}

// Certificates and revocation lists are signed with SHA-256 or SHA-384. File
// digests, signers and timestamps stay with SHA-256.
static int authority_algorithm(Bytes fields) {
    Bytes id;
    return algorithm_id(fields, &id) && (IS_OID(id, rsa256_oid) || IS_OID(id, rsa384_oid));
}

static int is_sha256(Bytes fields) {
    Bytes id;
    return algorithm_id(fields, &id) && IS_OID(id, sha256_oid);
}

static int digest_info(Bytes *fields, Bytes *digest) {
    Bytes block, alg;
    return der(fields, 0x30, &block, NULL) && der(&block, 0x30, &alg, NULL) && is_sha256(alg) &&
           der(&block, 4, digest, NULL) && digest->n == 32 && !block.n;
}

// Match the issuer and serial in the SignerIdentifier, not the first key
// in the untrusted certificate bag. Reject ambiguous identities.
static int find_leaf(Message *msg, int timestamp) {
    Bytes certs = msg->certificates;
    unsigned count = 0;
    while (certs.n) {
        Bytes cert, encoded, tbs, serial, issuer;
        // A timestamp's optional attribute certificate is not an issuer.
        if (timestamp && certs.p[0] == 0xa1) {
            if (!der(&certs, 0xa1, NULL, NULL) || certs.n)
                return 0;
            break;
        }
        if (++count > 16 || !der(&certs, 0x30, &cert, &encoded) ||
            !der(&cert, 0x30, &tbs, NULL) || !der(&tbs, 0xa0, NULL, NULL) ||
            !serial_number(&tbs, &serial) || !algorithm(&tbs, NULL) ||
            !der(&tbs, 0x30, NULL, &issuer))
            return 0;
        if (equal(issuer, msg->signer.issuer) && equal(serial, msg->signer.serial)) {
            if (msg->leaf.n && !(msg->several && equal(msg->leaf, encoded)))
                return 0; // The same bytes twice, as in files of other vendors, name one key
            msg->leaf = encoded;
        } else if (!msg->several) {
            if (msg->issuer.n)
                return 0; // only the two-certificate chain profile
            msg->issuer = encoded;
        }
    }
    return msg->leaf.n != 0;
}

enum ContentKind { INDIRECT_DATA, TIME_TOKEN, CATALOG };
static int message(Bytes input, Message *msg, enum ContentKind kind) {
    int timestamp = kind == TIME_TOKEN;
    Bytes outer, id, wrapper, fields, version, algorithms, alg, content, signers;
    if (!der(&input, 0x30, &outer, NULL) || input.n > (kind == INDIRECT_DATA ? 7u : 0u) ||
        !oid(&outer, &id) || !IS_OID(id, signed_oid) || !der(&outer, 0xa0, &wrapper, NULL) || outer.n ||
        !der(&wrapper, 0x30, &fields, NULL) || wrapper.n || !der(&fields, 2, &version, NULL) ||
        version.n != 1 || version.p[0] != (timestamp ? 3 : 1) || !der(&fields, 0x31, &algorithms, NULL) ||
        !der(&algorithms, 0x30, &alg, NULL) || algorithms.n || !is_sha256(alg) ||
        !der(&fields, 0x30, &content, NULL) || !oid(&content, &msg->content_id) ||
        !(timestamp ? IS_OID(msg->content_id, tstinfo_oid) :
          kind == CATALOG ? IS_OID(msg->content_id, ctl_oid) : IS_OID(msg->content_id, indirect_oid)) ||
        !der(&content, 0xa0, &wrapper, NULL) || content.n ||
        !der(&wrapper, timestamp ? 4 : 0x30, &msg->content, NULL) || wrapper.n ||
        !der(&fields, 0xa0, &msg->certificates, NULL) || !der(&fields, 0x31, &signers, NULL) || fields.n)
        return 0;
    // CAB reserves a padded signature span, outside the DER object.
    for (uint32_t i = 0; i < input.n; i++)
        if (input.p[i])
            return 0;
    Bytes signer, record;
    if (!der(&signers, 0x30, &signer, &record) || signers.n ||
        !signer_info(&record, &msg->signer) || !is_sha256(msg->signer.digest) ||
        !algorithm_id(msg->signer.encryption, &id) || !(IS_OID(id, rsa_oid) || IS_OID(id, rsa256_oid)))
        return 0;
    // Preserve the actual encoded length for the signature, including
    // long-form lengths. Only the IMPLICIT tag changes for verification.
    return der(&signer, 2, NULL, NULL) && der(&signer, 0x30, NULL, NULL) &&
           der(&signer, 0x30, NULL, NULL) && der(&signer, 0xa0, NULL, &msg->signed_attributes) &&
           find_leaf(msg, timestamp);
}

// For RFC 3161, bind the timestamp to the specific signing certificate
// named by its signed ESSCertIDv2 (SHA-256, with optional IssuerSerial).
static int timestamp_cert(Bytes values, const Message *msg) {
    Bytes signing, certs, first, digest, pair, names, name, serial;
    uint8_t actual[32];
    hash(msg->leaf, actual);
    if (!der(&values, 0x30, &signing, NULL) || values.n || !der(&signing, 0x30, &certs, NULL) ||
        signing.n || !der(&certs, 0x30, &first, NULL) ||
        !der(&first, 4, &digest, NULL) || digest.n != 32 || memcmp(digest.p, actual, 32))
        return 0;
    // RFC 5035: further identifiers name the only other certificates that may
    // be used in the validation. The attribute certificate beside a Microsoft
    // timestamp often does not match its identifier. None is used here, so
    // only the form of the list matters. The signature covers it.
    for (unsigned n = 0; certs.n; ++n) {
        Bytes additional;
        if (n == 8 || !der(&certs, 0x30, &additional, NULL) || !der(&additional, 4, &digest, NULL) ||
            digest.n != 32 || (additional.n && (!der(&additional, 0x30, NULL, NULL) || additional.n)))
            return 0;
    }
    return !first.n || (der(&first, 0x30, &pair, NULL) && !first.n &&
                        der(&pair, 0x30, &names, NULL) && der(&names, 0xa4, &name, NULL) && !names.n &&
                        equal(name, msg->signer.issuer) && serial_number(&pair, &serial) && !pair.n &&
                        equal(serial, msg->signer.serial));
}

// CMS requires exactly one contentType and messageDigest for this profile.
static int signed_attributes(const Message *msg) {
    Bytes list = msg->signer.attributes, previous = {0};
    int type = 0, digest = 0, timestamp = 0;
    while (list.n) {
        Bytes record, id, values, value;
        if (!der(&list, 0x30, NULL, &record))
            return 0;
        if (previous.n) {
            uint32_t n = previous.n < record.n ? previous.n : record.n;
            int order = memcmp(previous.p, record.p, n);
            if (order > 0 || (!order && previous.n >= record.n))
                return 0;
        }
        previous = record;
        if (!attribute(&record, &id, &values))
            return 0;
        if (IS_OID(id, type_oid)) {
            if (type++ || !oid(&values, &value) || values.n || !equal(value, msg->content_id))
                return 0;
        } else if (IS_OID(id, digest_oid)) {
            uint8_t actual[32];
            hash(msg->content, actual);
            if (digest++ || !der(&values, 4, &value, NULL) || values.n ||
                value.n != 32 || memcmp(actual, value.p, 32))
                return 0;
        } else if (IS_OID(id, ess_v2_oid)) {
            if (timestamp++ || !timestamp_cert(values, msg))
                return 0;
        }
    }
    return type && digest && (!IS_OID(msg->content_id, tstinfo_oid) || timestamp);
}

static int verify_signature(const Message *msg) {
    if (!signed_attributes(msg))
        return 0;
    br_x509_decoder_context dec;
    br_x509_decoder_init(&dec, NULL, NULL);
    br_x509_decoder_push(&dec, msg->leaf.p, msg->leaf.n);
    const br_x509_pkey *key = br_x509_decoder_get_pkey(&dec);
    if (!key || br_x509_decoder_isCA(&dec) || key->key_type != BR_KEYTYPE_RSA ||
        key->key.rsa.nlen < 256)
        return 0;
    uint8_t expected[32], actual[32];
    hash_implicit(msg->signed_attributes, 0x31, expected);
    return br_rsa_i31_pkcs1_vrfy(msg->signer.hash.p, msg->signer.hash.n, BR_HASH_OID_SHA256,
                                 32, &key->key.rsa, actual) && !memcmp(expected, actual, 32);
}

static int timestamp_token(const Message *msg, Message *tsa, Bytes *time) {
    Bytes unsigned_attrs = msg->signer.unauthenticated;
    while (unsigned_attrs.n) {
        Bytes id, values;
        if (!attribute(&unsigned_attrs, &id, &values))
            return 0;
        if (!IS_OID(id, timestamp_oid))
            continue;
        if (time->n || !message(values, tsa, TIME_TOKEN) || !verify_signature(tsa))
            return 0;
        Bytes content = tsa->content, fields, version, policy, imprint, serial;
        uint8_t actual[32];
        hash(msg->signer.hash, actual);
        if (!der(&content, 0x30, &fields, NULL) || content.n || !der(&fields, 2, &version, NULL) ||
            version.n != 1 || *version.p != 1 || !oid(&fields, &policy) ||
            !digest_info(&fields, &imprint) || memcmp(imprint.p, actual, 32) ||
            !serial_number(&fields, &serial) || !der(&fields, 0x18, time, NULL) || !time->n)
            return 0;
        // Accept optional accuracy and TSA name. No unknown extensions,
        // ordering policy or challenge/response nonce in this profile.
        if (fields.n && *fields.p == 0x30 && !der(&fields, 0x30, NULL, NULL))
            return 0;
        if (fields.n && (!der(&fields, 0xa0, NULL, NULL) || fields.n))
            return 0;
    }
    return time->n != 0;
}

static int number(Bytes data, unsigned pos, unsigned n, uint32_t *value) {
    uint32_t result = 0;
    if (pos > data.n || n > data.n - pos)
        return 0;
    for (unsigned i = pos; i < pos + n; i++) {
        if (data.p[i] < '0' || data.p[i] > '9')
            return 0;
        result = result * 10 + data.p[i] - '0';
    }
    *value = result;
    return 1;
}

static int parse_time(Bytes data, int utc, int fraction, AuthTime *time) {
    unsigned year_digits = utc ? 2 : 4;
    uint32_t year, month_day, clock;
    if (!number(data, 0, year_digits, &year) || !number(data, year_digits, 4, &month_day) ||
        !number(data, year_digits + 4, 6, &clock) || data.p[data.n - 1] != 'Z')
        return 0;
    if (data.n != year_digits + 11) {
        uint32_t sub;
        if (!fraction || data.n < 17 || data.n > 25 || data.p[14] != '.' ||
            !number(data, 15, data.n - 16, &sub) || data.p[data.n - 2] == '0')
            return 0;
    }
    if (utc)
        year += year < 50 ? 2000 : 1900;
    uint32_t month = month_day / 100, day = month_day % 100;
    static const uint8_t days[] = {31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
    int leap = month == 2 && !(year % 4) && (year % 100 || !(year % 400));
    if (!year || !month || month > 12 || !day || day > days[month - 1] + (uint32_t)leap ||
        clock / 10000 >= 24 || clock / 100 % 100 >= 60 || clock % 100 >= 60)
        return 0;
    *time = (AuthTime){year * 10000 + month_day, clock};
    return 1;
}

static int certificate_time(Bytes *fields, AuthTime *time) {
    Bytes value;
    if (!fields->n || (fields->p[0] != 0x17 && fields->p[0] != 0x18))
        return 0;
    uint8_t tag = fields->p[0];
    return der(fields, tag, &value, NULL) && parse_time(value, tag == 0x17, 0, time);
}

// Metadata-only use by the read-only certificate store.
int wxe_certificate_time(Bytes *fields, AuthTime *time) {
    return certificate_time(fields, time);
}

static int before(AuthTime a, AuthTime b) {
    return a.date < b.date || (a.date == b.date && a.clock < b.clock);
}

typedef AuthCertificate Certificate;

// Narrow X.509 v3 profile for code signing. No alternative names as
// issuer IDs, cross-certificates, policy mapping or path construction.
static int certificate(Bytes bytes, Certificate *cert) {
    Bytes outer, tbs, alg, bits, wrapper, version, inner_alg, validity, extensions;
    cert->encoded = bytes;
    cert->key_id = cert->authority_id = (Bytes){0};
    if (!der(&bytes, 0x30, &outer, NULL) || bytes.n || !der(&outer, 0x30, &tbs, &cert->tbs) ||
        !der(&outer, 0x30, &alg, NULL) || !authority_algorithm(alg) ||
        !der(&outer, 3, &bits, NULL) || outer.n || bits.n < 2 || bits.p[0] ||
        !der(&tbs, 0xa0, &wrapper, NULL) || !der(&wrapper, 2, &version, NULL) || wrapper.n ||
        version.n != 1 || version.p[0] != 2 || !serial_number(&tbs, &cert->serial) ||
        cert->serial.p[0] & 128 || !der(&tbs, 0x30, &inner_alg, NULL) || !equal(alg, inner_alg) ||
        !der(&tbs, 0x30, NULL, &cert->issuer) || !der(&tbs, 0x30, &validity, NULL) ||
        !certificate_time(&validity, &cert->start) || !certificate_time(&validity, &cert->end) ||
        validity.n || !der(&tbs, 0x30, NULL, &cert->subject) ||
        !der(&tbs, 0x30, &cert->public_key, NULL) ||
        !der(&tbs, 0xa3, &extensions, NULL) || tbs.n ||
        !der(&extensions, 0x30, &cert->extensions, NULL) || extensions.n)
        return 0;
    cert->signature = (Bytes){bits.p + 1, bits.n - 1};
    cert->algorithm = alg;
    return 1;
}

static int valid_at(const Certificate *cert, AuthTime time) {
    return !before(time, cert->start) && !before(cert->end, time);
}

// RFC 3161 wants the purpose of a timestamp service marked as critical.
// Microsoft's services of 2018 and before did not do so, and Windows accepts
// them. It still has to be the only purpose.
static int extended_usage(Bytes data, int timestamp, int authority) {
    static const uint8_t usage[] = {43, 6, 1, 5, 5, 7, 3};
    Bytes list, id;
    int found = 0;
    if (!der(&data, 0x30, &list, NULL) || data.n)
        return 0;
    while (list.n) {
        if (!oid(&list, &id))
            return 0;
        if (id.n == sizeof usage + 1 && !memcmp(id.p, usage, sizeof usage) &&
            id.p[sizeof usage] == (timestamp ? 8 : 3))
            found++;
        else if (timestamp && !authority)
            return 0;
    }
    return found == 1;
}

// For a certificate that usage() accepted.
static int has_purpose(const Certificate *cert, const Bytes *wanted) {
    if (!wanted)
        return 1;
    for (Bytes extensions = cert->extensions; extensions.n;) {
        Bytes ext, id, value, list;
        if (!der(&extensions, 0x30, &ext, NULL) || !oid(&ext, &id))
            return 0;
        if (id.n != 3 || id.p[0] != 85 || id.p[1] != 29 || id.p[2] != 37)
            continue;
        if ((ext.n && *ext.p == 1 && !der(&ext, 1, NULL, NULL)) || !der(&ext, 4, &value, NULL) ||
            !der(&value, 0x30, &list, NULL))
            return 0;
        while (list.n) {
            if (!oid(&list, &id))
                return 0;
            for (const Bytes *w = wanted; w->n; ++w)
                if (equal(id, *w))
                    return 1;
        }
    }
    return 0;
}

static int authority_key(Bytes value, Bytes *key) {
    Bytes fields;
    return !key->n && der(&value, 0x30, &fields, NULL) && !value.n &&
           der(&fields, 0x80, key, NULL) && key->n == 20 && !fields.n;
}

static int usage(Certificate *cert, int timestamp, int authority) {
    Bytes extensions = cert->extensions;
    int basic = 0, key = 0, extended = 0, policies = 0;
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
        if (kind == 14) {
            if (cert->key_id.n || !der(&value, 4, &cert->key_id, NULL) ||
                cert->key_id.n != 20 || value.n)
                return 0;
        } else if (kind == 35) {
            if (!authority_key(value, &cert->authority_id))
                return 0;
        } else if (kind == 19) { // Basic constraints
            if (basic++ || !critical || !der(&value, 0x30, &body, NULL) || value.n)
                return 0;
            if (authority && (!der(&body, 1, &flag, NULL) || flag.n != 1 || *flag.p != 255))
                return 0;
            if (body.n)
                return 0;
        } else if (kind == 15) { // keyCertSign + cRLSign, or digitalSignature
            uint8_t needed = authority ? 6 : 128;
            if (key++ || !der(&value, 3, &body, NULL) || value.n || body.n < 2 || *body.p > 7 ||
                (body.p[1] & needed) != needed || (!authority && (body.p[1] & 4)))
                return 0;
        } else if (kind == 37) {
            if (extended++ || !extended_usage(value, timestamp, authority))
                return 0;
        } else if (kind == 32) {
            // Certificate policies. No caller asks for a certain one, and the
            // extensions that would make one necessary are refused below.
            if (policies++ || !der(&value, 0x30, &body, NULL) || value.n || !body.n)
                return 0;
        } else if (critical || kind == 30 || kind == 33 || kind == 36 || kind == 54)
            return 0; // Unsupported mandatory extensions/constraints
    }
    return basic && (authority ? key && cert->key_id.n : extended);
}

static int verify_authority(const Certificate *parent, Bytes tbs, Bytes algorithm, Bytes signature) {
    br_x509_decoder_context dec;
    br_x509_decoder_init(&dec, NULL, NULL);
    br_x509_decoder_push(&dec, parent->encoded.p, parent->encoded.n);
    const br_x509_pkey *key = br_x509_decoder_get_pkey(&dec);
    if (!key || !br_x509_decoder_isCA(&dec) || key->key_type != BR_KEYTYPE_RSA ||
        key->key.rsa.nlen < 256)
        return 0;
    uint8_t expected[48], actual[48];
    Bytes id;
    const uint8_t *name = BR_HASH_OID_SHA256;
    size_t size = 32;
    if (!algorithm_id(algorithm, &id))
        return 0;
    if (IS_OID(id, rsa384_oid)) {
        br_sha384_context ctx;
        br_sha384_init(&ctx);
        br_sha384_update(&ctx, tbs.p, tbs.n);
        br_sha384_out(&ctx, expected);
        name = BR_HASH_OID_SHA384;
        size = 48;
    } else if (IS_OID(id, rsa256_oid)) {
        hash(tbs, expected);
    } else {
        return 0;
    }
    return br_rsa_i31_pkcs1_vrfy(signature.p, signature.n, name, size, &key->key.rsa, actual) &&
           !memcmp(expected, actual, size);
}

static int certificate_signature(const Certificate *child, const Certificate *parent) {
    return equal(child->issuer, parent->subject) &&
           (child == parent || equal(child->authority_id, parent->key_id)) &&
           verify_authority(parent, child->tbs, child->algorithm, child->signature);
}

typedef struct {
    Certificate signer, issuer;
} Chain;

static int verify_chain(Chain *chain, const Message *msg, const Certificate *root,
                        AuthTime at, int timestamp) {
    Certificate *issuer = &chain->issuer, *signer = &chain->signer;
    return certificate(msg->leaf, signer) && certificate(msg->issuer, issuer) &&
           valid_at(signer, at) && valid_at(issuer, at) && usage(signer, timestamp, 0) &&
           usage(issuer, timestamp, 1) && certificate_signature(issuer, root) &&
           certificate_signature(signer, issuer);
}

// Only complete, directly issued CRLs are supported. Authenticode
// rejects partitioned lists and other scoped revocation lists.
// A partitioned TLS CRL is usable only for its exact distribution point
// and its declared certificate type. Reject indirect and reason subsets.
static int tls_crl_scope(Bytes value, Bytes uri, int ca) {
    Bytes seq, name, full, url, only;
    if (!der(&value, 0x30, &seq, NULL) || value.n || !seq.n) return 0;
    if (seq.p[0] == 0xa0) {
        if (!der(&seq, 0xa0, &name, NULL) || !der(&name, 0xa0, &full, NULL) || name.n ||
            !der(&full, 0x86, &url, NULL) || full.n || !equal(url, uri)) return 0;
    }
    return !seq.n || (der(&seq, ca ? 0x82 : 0x81, &only, NULL) && !seq.n &&
                      only.n == 1 && *only.p == 0xff);
}

static int crl_extensions(Bytes *tbs, Bytes key_id, Bytes uri, int ca) {
    static const uint8_t ca_version[] = {43, 6, 1, 4, 1, 130, 55, 21, 1};
    static const uint8_t next_publish[] = {43, 6, 1, 4, 1, 130, 55, 21, 4};
    Bytes wrapper, extensions, authority = {0};
    int number = 0, version = 0, publish = 0, scope = 0;
    if (!der(tbs, 0xa0, &wrapper, NULL) || tbs->n ||
        !der(&wrapper, 0x30, &extensions, NULL) || wrapper.n)
        return 0;
    while (extensions.n) {
        Bytes ext, id, value, integer;
        if (!der(&extensions, 0x30, &ext, NULL) || !oid(&ext, &id)) return 0;
        if (uri.n && id.n == 3 && id.p[0] == 85 && id.p[1] == 29 && id.p[2] == 28) {
            Bytes critical;
            if (scope++ || !der(&ext, 1, &critical, NULL) || critical.n != 1 || *critical.p != 0xff ||
                !der(&ext, 4, &value, NULL) || ext.n || !tls_crl_scope(value, uri, ca)) return 0;
            continue;
        }
        // All other supported extensions are non-critical.
        if (!der(&ext, 4, &value, NULL) || ext.n) return 0;
        if (id.n == 3 && id.p[0] == 85 && id.p[1] == 29 && id.p[2] == 35) {
            if (!authority_key(value, &authority))
                return 0;
        } else if (id.n == 3 && id.p[0] == 85 && id.p[1] == 29 && id.p[2] == 20) {
            if (number++ || !serial_number(&value, &integer) || value.n ||
                integer.n > 20 || (integer.p[0] & 128))
                return 0;
        } else if (IS_OID(id, ca_version)) {
            if (version++)
                return 0;
        } else if (IS_OID(id, next_publish)) {
            if (publish++)
                return 0;
        } else
            return 0;
    }
    return number && authority.n && equal(authority, key_id);
}

static uint32_t check_crl(Bytes bytes, AuthTime now, const Certificate *ca,
                          const Certificate *first, const Certificate *second, Bytes uri, int is_ca) {
    Bytes outer, tbs, encoded, alg, id, bits, version, inner_alg, issuer;
    AuthTime issued, next;
    if (!der(&bytes, 0x30, &outer, NULL) || bytes.n || !der(&outer, 0x30, &tbs, &encoded) ||
        !der(&outer, 0x30, &alg, NULL) || !authority_algorithm(alg) ||
        !der(&outer, 3, &bits, NULL) || outer.n || bits.n < 2 || bits.p[0] ||
        !der(&tbs, 2, &version, NULL) || version.n != 1 || version.p[0] != 1 ||
        !der(&tbs, 0x30, &inner_alg, NULL) || !equal(alg, inner_alg) ||
        !der(&tbs, 0x30, NULL, &issuer) || !equal(issuer, ca->subject) ||
        !certificate_time(&tbs, &issued) || !valid_at(ca, issued) || before(now, issued) ||
        !verify_authority(ca, encoded, alg, (Bytes){bits.p + 1, bits.n - 1}))
        return AUTH_OFFLINE;
    if (tbs.n && (tbs.p[0] == 0x17 || tbs.p[0] == 0x18)) {
        if (!certificate_time(&tbs, &next) || !before(now, next))
            return AUTH_OFFLINE;
    } else if (!before(ca->end, now))
        // Microsoft uses omitted nextUpdate for the CA's final CRL.
        // Restrict this case to an authority that has already expired.
        return AUTH_OFFLINE;
    Bytes list = {0};
    if (tbs.n && *tbs.p == 0x30 && (!der(&tbs, 0x30, &list, NULL) || !list.n))
        return AUTH_OFFLINE;
    if (!crl_extensions(&tbs, ca->key_id, uri, is_ca))
        return AUTH_OFFLINE;
    while (list.n) {
        Bytes entry, serial;
        AuthTime when;
        // Accept a single non-critical reasonCode on a direct, full CRL.
        // Every matching serial remains revoked, including certificateHold.
        if (!der(&list, 0x30, &entry, NULL) || !serial_number(&entry, &serial) ||
            (serial.p[0] & 128) || !certificate_time(&entry, &when))
            return AUTH_OFFLINE;
        if (entry.n) {
            static const uint8_t reason_oid[] = {85, 29, 21};
            Bytes extensions, ext, value, reason;
            if (!der(&entry, 0x30, &extensions, NULL) || entry.n ||
                !der(&extensions, 0x30, &ext, NULL) || extensions.n ||
                !oid(&ext, &id) || !IS_OID(id, reason_oid) ||
                !der(&ext, 4, &value, NULL) || ext.n ||
                !der(&value, 10, &reason, NULL) || value.n || reason.n != 1 ||
                reason.p[0] == 7 || reason.p[0] == 8 || reason.p[0] > 10)
                return AUTH_OFFLINE;
        }
        if (equal(serial, first->serial) || (second && equal(serial, second->serial)))
            return AUTH_REVOKED;
    }
    return 0;
}

static uint32_t revocation(Bytes bytes, AuthTime now, const Certificate *ca,
                           const Certificate *first, const Certificate *second) {
    return check_crl(bytes, now, ca, first, second, (Bytes){0}, 0);
}

uint32_t wxe_tls_crl(Bytes bytes, AuthTime now, const Certificate *issuer,
                     const Certificate *subject, Bytes uri, int is_ca) {
    if (!uri.n || !equal(subject->issuer, issuer->subject) || !issuer->key_id.n)
        return AUTH_OFFLINE;
    return check_crl(bytes, now, issuer, subject, NULL, uri, is_ca);
}

// ---- Single certificates for the chain functions of crypt32
// Microsoft PKI repository, MicRooCerAut_2010-06-23.crt and
// MicRooCerAut2011_2011_03_22.crt. Only an exact DER match can be an anchor.
static const uint8_t root_hashes[2][32] = {
    {0xdf, 0x54, 0x5b, 0xf9, 0x19, 0xa2, 0x43, 0x9c, 0x36, 0x98, 0x3b, 0x54, 0xcd, 0xfc, 0x90, 0x3d,
     0xfa, 0x4f, 0x37, 0xd3, 0x99, 0x6d, 0x8d, 0x84, 0xb4, 0xc3, 0x1e, 0xec, 0x6f, 0x3c, 0x16, 0x3e},
    {0x84, 0x7d, 0xf6, 0xa7, 0x84, 0x97, 0x94, 0x3f, 0x27, 0xfc, 0x72, 0xeb, 0x93, 0xf9, 0xa6, 0x37,
     0x32, 0x0a, 0x02, 0xb5, 0x61, 0xd0, 0xa9, 0x1b, 0x09, 0xe8, 0x7a, 0x78, 0x07, 0xed, 0x7c, 0x61}};

// 1 for the root of 2010, 2 for that of 2011, 0 for any other certificate.
int wxe_code_root(Bytes bytes, Certificate *cert) {
    uint8_t fingerprint[32];
    hash(bytes, fingerprint);
    for (int i = 0; i < 2; ++i)
        if (!memcmp(fingerprint, root_hashes[i], sizeof fingerprint))
            return certificate(bytes, cert) && usage(cert, 0, 1) && certificate_signature(cert, cert) ? i + 1 : 0;
    return 0;
}
int wxe_code_certificate(Bytes bytes, Certificate *cert, int timestamp, int authority) {
    return certificate(bytes, cert) && usage(cert, timestamp, authority);
}
int wxe_code_issued(const Certificate *child, const Certificate *parent) {
    return child != parent && certificate_signature(child, parent);
}
uint32_t wxe_code_crl(Bytes bytes, AuthTime now, const Certificate *issuer, const Certificate *subject) {
    return equal(subject->issuer, issuer->subject) ? revocation(bytes, now, issuer, subject, NULL) : AUTH_OFFLINE;
}

// A signed catalog authenticates the list itself. Matching a member to
// external file data requires a separate digest comparison by the caller.
int wxe_catalog_v2(Bytes fields, Bytes *attrs, Bytes *members) {
    Bytes usage, id, identifier, algorithm, entries, extensions;
    AuthTime time;
    if (!der(&fields, 0x30, &usage, NULL) || !oid(&usage, &id) || usage.n ||
        !IS_OID(id, catalog_oid) || !der(&fields, 4, &identifier, NULL) || identifier.n != 16 ||
        !certificate_time(&fields, &time) || !der(&fields, 0x30, &algorithm, NULL) ||
        !algorithm_id(algorithm, &id) || !IS_OID(id, catalog_v2_oid) ||
        !der(&fields, 0x30, &entries, NULL) || !entries.n)
        return 0;
    if (members)
        *members = entries;
    while (entries.n) {
        Bytes item, key, attributes;
        if (!der(&entries, 0x30, &item, NULL) || !der(&item, 4, &key, NULL) || (key.n != 20 && key.n != 32) ||
            !der(&item, 0x31, &attributes, NULL) || item.n)
            return 0;
        while (attributes.n) {
            Bytes record, values;
            if (!der(&attributes, 0x30, NULL, &record) || !attribute(&record, &id, &values))
                return 0;
        }
    }
    Bytes list = {0};
    if (fields.n && (!der(&fields, 0xa0, &extensions, NULL) || fields.n ||
                     !der(&extensions, 0x30, &list, NULL) || extensions.n))
        return 0;
    if (attrs)
        *attrs = list;
    return 1;
}

// The content of AppxSignature.p7x. It has the type of an installer database, so
// the identifier of the package format has to match as well. The digest is
// "APPX" followed by named SHA-256 values.
static int package_digests(Bytes fields, AuthPackage *out) {
    static const uint8_t format[] = {0x4b, 0xdf, 0xc5, 0x0a, 0x07, 0xce, 0xe2, 0x4d,
                                     0xb7, 0x6e, 0x23, 0xc8, 0x39, 0xa0, 0x9f, 0xd1};
    static const char names[][5] = {"AXPC", "AXCD", "AXCT", "AXBM", "AXCI"};
    Bytes object, id, info, version, guid, block, alg, data;
    if (!der(&fields, 0x30, &object, NULL) || !oid(&object, &id) || !IS_OID(id, installer_oid) ||
        !der(&object, 0x30, &info, NULL) || object.n || !der(&info, 2, &version, NULL) ||
        !der(&info, 4, &guid, NULL) || guid.n != sizeof format || memcmp(guid.p, format, sizeof format) ||
        !der(&fields, 0x30, &block, NULL) || fields.n || !der(&block, 0x30, &alg, NULL) || !is_sha256(alg) ||
        !der(&block, 4, &data, NULL) || block.n || data.n < 4 || memcmp(data.p, "APPX", 4) || (data.n - 4) % 36)
        return 0;
    AuthPackage found = {0};
    uint8_t *targets[] = {found.contents, found.directory, found.types, found.blocks, found.integrity};
    unsigned seen = 0;
    for (uint32_t at = 4; at < data.n; at += 36) {
        unsigned i = 0;
        while (i < 5 && memcmp(data.p + at, names[i], 4)) ++i;
        if (i == 5 || seen & 1u << i)
            return 0;
        seen |= 1u << i;
        memcpy(targets[i], data.p + at + 4, 32);
    }
    if ((seen & 15) != 15)
        return 0;
    found.has_integrity = seen >> 4;
    if (out)
        *out = found;
    return 1;
}

enum FileKind { CAB_FILE, PE_FILE, CATALOG_FILE, MSI_FILE, PACKAGE_FILE };
static uint32_t file_digest(Bytes fields, const uint8_t digest[32], enum FileKind kind) {
    Bytes object, id, expected;
    if (!der(&fields, 0x30, &object, NULL) || !oid(&object, &id) ||
        !(kind == PE_FILE ? IS_OID(id, image_oid) :
          kind == MSI_FILE ? IS_OID(id, installer_oid) : IS_OID(id, cabinet_oid)) ||
        !digest_info(&fields, &expected) || fields.n)
        return AUTH_BAD_MESSAGE;
    return memcmp(expected.p, digest, 32) ? AUTH_BAD_DIGEST : 0;
}

// The profile of Microsoft's own files, with its revocation lists.
static uint32_t microsoft_message(Bytes signature, const uint8_t digest[32], const AuthStore *store,
                               enum FileKind kind) {
    Message msg = {0};
    if (!message(signature, &msg, kind == CATALOG_FILE ? CATALOG : INDIRECT_DATA))
        return AUTH_BAD_MESSAGE;
    if (kind == CATALOG_FILE) {
        if (!wxe_catalog_v2(msg.content, NULL, NULL))
            return AUTH_BAD_MESSAGE;
    } else if (kind == PACKAGE_FILE) {
        if (!package_digests(msg.content, NULL))
            return AUTH_BAD_MESSAGE;
    } else {
        uint32_t status = file_digest(msg.content, digest, kind);
        if (status)
            return status;
    }
    if (!verify_signature(&msg))
        return AUTH_BAD_DIGEST;
    Message tsa = {0};
    Bytes time = {0};
    AuthTime at;
    if (!timestamp_token(&msg, &tsa, &time) || !parse_time(time, 0, 1, &at))
        return AUTH_BAD_TIMESTAMP;
    if (!store || !store->root.n)
        return AUTH_UNTRUSTED_ROOT;
    uint8_t fingerprint[32];
    hash(store->root, fingerprint);
    Certificate root;
    if (memcmp(fingerprint, root_hashes[0], sizeof fingerprint) || !certificate(store->root, &root) ||
        !valid_at(&root, store->now) || !valid_at(&root, at) || !usage(&root, 0, 1) ||
        !certificate_signature(&root, &root))
        return AUTH_UNTRUSTED_ROOT;
    Chain signing, timestamp;
    if (before(store->now, at) || !verify_chain(&timestamp, &tsa, &root, at, 1))
        return AUTH_BAD_TIMESTAMP;
    // Code signing and timestamping can use different Microsoft PKIs. The
    // issuing certificate names its root. Both CRL paths are checked.
    Certificate other;
    Certificate *anchor = &root;
    Bytes signing_crl = store->signing_crl;
    Certificate issuing;
    if (!certificate(msg.issuer, &issuing))
        return AUTH_BAD_CHAIN;
    if (!equal(issuing.issuer, root.subject) && store->root2011.n) {
        hash(store->root2011, fingerprint);
        if (memcmp(fingerprint, root_hashes[1], sizeof fingerprint) || !certificate(store->root2011, &other) ||
            !valid_at(&other, store->now) || !valid_at(&other, at) || !usage(&other, 0, 1) ||
            !certificate_signature(&other, &other))
            return AUTH_UNTRUSTED_ROOT;
        anchor = &other;
        signing_crl = store->signing2011_crl;
    }
    if (!verify_chain(&signing, &msg, anchor, at, 0) || !has_purpose(&signing.signer, store->purposes))
        return AUTH_BAD_CHAIN;
    uint32_t status = revocation(store->root_crl, store->now, &root,
                                 &timestamp.issuer, anchor == &root ? &signing.issuer : NULL);
    if (anchor != &root)
        status = auth_both(status, revocation(store->root2011_crl, store->now, anchor, &signing.issuer, NULL));
    // Several authorities below a root sign code. Each list counts only
    // for the authority that issued and signed it.
    uint32_t signer = revocation(signing_crl, store->now, &signing.issuer, &signing.signer, NULL);
    for (unsigned i = 0; i < 2 && signer == (uint32_t)AUTH_OFFLINE; i++)
        signer = revocation(store->signing2024_crl[i], store->now, &signing.issuer, &signing.signer, NULL);
    status = auth_both(status, signer);
    uint32_t clock = revocation(store->timestamp_crl, store->now, &timestamp.issuer, &timestamp.signer, NULL);
    if (clock == (uint32_t)AUTH_OFFLINE)
        clock = revocation(store->timestamp2010_crl, store->now, &timestamp.issuer, &timestamp.signer, NULL);
    status = auth_both(status, clock);
    const Certificate *chain[AUTH_CHAIN] = {&signing.signer, &signing.issuer, anchor};
    if (!status && store->record && !store->record(store->context, chain, &msg.signer, at, anchor != &root ? AUTH_MICROSOFT_2011 : AUTH_MICROSOFT))
        return AUTH_NO_MEMORY;
    return status;
}

#include "authenticode_legacy.h"
#include "authenticode_vendor.h"

static uint32_t verify_message(Bytes signature, const uint8_t digest[32], const AuthStore *store,
                               enum FileKind kind) {
    uint32_t status = microsoft_message(signature, digest, store, kind);
    if (!status || !store || (!store->legacy && !store->revoked))
        return status;
    // A file of Microsoft keeps its own error, such as a missing list.
    uint32_t vendor = vendor_message(signature, digest, store, kind);
    return !vendor || status == (uint32_t)AUTH_BAD_MESSAGE ? vendor : status;
}
// The signatures that the first one carries in an attribute without a signature
// of its own. Each covers the whole file as if it were alone. Returns their
// number, UINT32_MAX if the message is damaged, and finds the one at INDEX.
static uint32_t further_signatures(Bytes input, uint32_t index, Bytes *found) {
    static const uint8_t nested_oid[] = {43, 6, 1, 4, 1, 130, 55, 2, 4, 1};
    Bytes outer, id, wrapper, fields, signers, values, one;
    Signer signer = {0};
    uint32_t count = 0;
    *found = (Bytes){0};
    if (!der(&input, 0x30, &outer, NULL) || !oid(&outer, &id) || !IS_OID(id, signed_oid) ||
        !der(&outer, 0xa0, &wrapper, NULL) || outer.n || !der(&wrapper, 0x30, &fields, NULL) || wrapper.n ||
        !der(&fields, 2, NULL, NULL) || !der(&fields, 0x31, NULL, NULL) || !der(&fields, 0x30, NULL, NULL) ||
        !der(&fields, 0xa0, NULL, NULL) || !der(&fields, 0x31, &signers, NULL) || fields.n ||
        !signer_info(&signers, &signer) || signers.n)
        return UINT32_MAX;
    for (Bytes list = signer.unauthenticated; list.n;) {
        if (!attribute(&list, &id, &values))
            return UINT32_MAX;
        while (IS_OID(id, nested_oid) && values.n) {
            if (!der(&values, 0x30, NULL, &one))
                return UINT32_MAX;
            if (count++ == index)
                *found = one;
        }
    }
    return count;
}
// A file's signature with SHA-256 or, from before 2016, with SHA-1. CHECKED is
// the one that was accepted: 0, or 1 for the new one beside an old one.
static uint32_t verify_either(Bytes signature, const uint8_t digest[32], const uint8_t old[20],
                              const AuthStore *store, enum FileKind kind, uint32_t *checked) {
    // The digest algorithms are signed, so a file belongs to one profile only.
    uint32_t result = verify_message(signature, digest, store, kind);
    if (result != (uint32_t)AUTH_BAD_MESSAGE || !store)
        return result;
    AuthStore quiet = *store;
    if (!store->legacy)
        quiet.record = NULL;
    const uint32_t legacy = legacy_message(signature, old, &quiet, kind);
    if (store->legacy || legacy == (uint32_t)AUTH_BAD_DIGEST)
        result = legacy;
    // An old signature for old systems, whose chain is not enough here, often
    // comes with a new one. That counts only beside an intact old one: its
    // digest belongs to this file, and its signer signed it.
    Bytes second;
    if (result && legacy != (uint32_t)AUTH_BAD_MESSAGE && legacy != (uint32_t)AUTH_BAD_DIGEST &&
        further_signatures(signature, 0, &second) == 1) {
        result = verify_message(second, digest, store, kind);
        *checked = !result;
    }
    return result;
}
// The same for a caller that names one of several signatures, or that wants to
// know their number. Asking for the number alone changes nothing in the result.
static uint32_t verify_chosen(Bytes signature, const uint8_t digest[32], const uint8_t old[20],
                              const AuthStore *store, enum FileKind kind) {
    AuthChoice *choice = store ? store->choice : NULL;
    uint32_t checked = 0;
    if (!choice)
        return verify_either(signature, digest, old, store, kind, &checked);
    // Index 0 is the message itself. The number before it is that of no further one.
    Bytes one;
    choice->others = further_signatures(signature, choice->index - 1, &one);
    if (choice->others == UINT32_MAX) {
        choice->others = 0;
        return AUTH_BAD_MESSAGE;
    }
    uint32_t result;
    if (!choice->only) {
        result = verify_either(signature, digest, old, store, kind, &checked);
    } else if (choice->index > choice->others) {
        return AUTH_NO_SIGNATURE;
    } else {
        checked = choice->index;
        result = verify_message(checked ? one : signature, digest, store, kind);
        if (!checked && store->legacy && result == (uint32_t)AUTH_BAD_MESSAGE)
            result = legacy_message(signature, old, store, kind);
    }
    if (!result)
        choice->checked = checked;
    return result;
}
#include "authenticode_msi.h"

enum { BUFFER = 65536, MAX_SIGNATURE = 1024 * 1024 };
typedef struct {
    void *file;
    AuthRead read;
    uint8_t *buf;
    br_sha256_context hash;
    br_sha1_context legacy;
    uint32_t size, pos, end;
} Reader;

static void update(Reader *r, const void *data, uint32_t n) {
    br_sha256_update(&r->hash, data, n);
    br_sha1_update(&r->legacy, data, n);
}

static uint32_t image_header(Reader *r) {
    uint8_t *h = r->buf;
    uint32_t pe = le32(h + 60);
    if (pe < 64 || pe > BUFFER - 24 || pe + 24 > r->size ||
        !r->read(r->file, h + 64, pe + 24 - 64) || le32(h + pe) != 0x4550)
        return AUTH_BAD_MESSAGE;
    unsigned n = le16(h + pe + 6), len = le16(h + pe + 20);
    r->pos = pe + 24 + len + n * 40;
    if (!n || n > 96 || len < 2 || r->pos > BUFFER || r->pos > r->size ||
        !r->read(r->file, h + pe + 24, len + n * 40))
        return AUTH_BAD_MESSAGE;
    const uint8_t *opt = h + pe + 24;
    unsigned directories = le16(opt) == 0x10b ? 96 : le16(opt) == 0x20b ? 112 : 0;
    if (!directories || len < directories + 40 || le32(opt + directories - 4) < 5)
        return AUTH_NO_SIGNATURE;
    const uint8_t *security = opt + directories + 32;
    r->end = le32(security);
    if (!r->end && !le32(security + 4))
        return AUTH_NO_SIGNATURE;
    uint32_t expected = le32(opt + 60);
    if ((r->end & 7) || expected < r->pos || expected > r->end || r->end > r->size ||
        le32(security + 4) != r->size - r->end)
        return AUTH_BAD_MESSAGE;
    // This profile requires contiguous raw sections in file order. It
    // permits an overlay before the final certificate table and hashes it.
    for (unsigned i = 0; i < n; i++) {
        const uint8_t *section = opt + len + i * 40;
        uint32_t length = le32(section + 16);
        if (length && (le32(section + 20) != expected || length > r->end - expected))
            return AUTH_BAD_MESSAGE;
        expected += length;
    }
    // Exclude the PE checksum and IMAGE_DIRECTORY_ENTRY_SECURITY itself.
    update(r, h, pe + 24 + 64);
    update(r, opt + 68, security - (opt + 68));
    update(r, security + 8, h + r->pos - (security + 8));
    return 0;
}

static uint32_t cabinet_header(Reader *r) {
    const uint8_t *header = r->buf;
    if (!(le16(header + 30) & 4))
        return AUTH_NO_SIGNATURE;
    r->end = le32(header + 8);
    // Reject split volumes and nonstandard reserved data. The signed file
    // table must immediately follow the CFFOLDER array.
    if (le16(header + 30) != 4 || le32(header + 4) || le32(header + 36) != 20 ||
        le32(header + 40) != 0x100000 || le32(header + 52) || le32(header + 44) != r->end ||
        !le16(header + 26) || le32(header + 16) != 60 + 8u * le16(header + 26) ||
        le32(header + 16) >= r->end || r->end >= r->size || le32(header + 48) != r->size - r->end)
        return AUTH_BAD_MESSAGE;
    // The CAB SIP omits reserved1 and the signature bookkeeping.
    update(r, header, 4);
    update(r, header + 8, 26);
    update(r, header + 56, r->pos - 56);
    return 0;
}

static uint32_t verify_file(Reader *r, const AuthStore *store) {
    if (r->size < r->pos)
        return AUTH_NO_SIGNATURE;
    if (!r->read(r->file, r->buf, r->pos))
        return AUTH_NOT_READABLE;
    if (r->buf[0] == 0x30) {
        if (r->size > MAX_SIGNATURE)
            return AUTH_BAD_MESSAGE;
        if (r->size > BUFFER) {
            uint8_t *full = malloc(r->size);
            if (!full)
                return AUTH_NO_MEMORY;
            for (uint32_t i = 0; i < r->pos; i++)
                full[i] = r->buf[i];
            free(r->buf);
            r->buf = full;
        }
        if (!r->read(r->file, r->buf + r->pos, r->size - r->pos))
            return AUTH_NOT_READABLE;
        return verify_message((Bytes){r->buf, r->size}, NULL, store, CATALOG_FILE);
    }
    static const uint8_t compound[] = {0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1};
    if (!memcmp(r->buf, compound, sizeof compound)) {
        // The digest follows the names, not the order in the file.
        uint8_t *full = malloc(r->size);
        if (!full)
            return AUTH_NO_MEMORY;
        for (uint32_t i = 0; i < r->pos; i++)
            full[i] = r->buf[i];
        uint32_t result = r->read(r->file, full + r->pos, r->size - r->pos) ?
                              verify_storage(full, r->size, store) : (uint32_t)AUTH_NOT_READABLE;
        free(full);
        return result;
    }
    int pe = le16(r->buf) == 0x5a4d;
    if (!pe && memcmp(r->buf, "MSCF", 4))
        return AUTH_UNSUPPORTED;
    br_sha256_init(&r->hash);
    br_sha1_init(&r->legacy);
    uint32_t status = pe ? image_header(r) : cabinet_header(r);
    if (status)
        return status;
    uint32_t size = r->size - r->end;
    if (size < 8 || size > MAX_SIGNATURE)
        return AUTH_BAD_MESSAGE;
    for (uint32_t left = r->end - r->pos; left;) {
        uint32_t n = left < BUFFER ? left : BUFFER;
        if (!r->read(r->file, r->buf, n))
            return AUTH_NOT_READABLE;
        update(r, r->buf, n);
        left -= n;
    }
    uint8_t digest[32];
    br_sha256_out(&r->hash, digest);
    if (size > BUFFER) {
        free(r->buf);
        if (!(r->buf = malloc(size)))
            return AUTH_NO_MEMORY;
    }
    if (!r->read(r->file, r->buf, size))
        return AUTH_NOT_READABLE;
    Bytes signature = {r->buf, size};
    if (pe) {
        // A single WIN_CERTIFICATE containing a PKCS#7 signature.
        if (le32(r->buf) != size || le32(r->buf + 4) != 0x00020200)
            return AUTH_BAD_MESSAGE;
        signature = (Bytes){r->buf + 8, size - 8};
    }
    uint8_t old[20];
    br_sha1_out(&r->legacy, old);
    return verify_chosen(signature, digest, old, store, pe ? PE_FILE : CAB_FILE);
}

uint32_t auth_file(void *file, AuthRead read, uint32_t size, const AuthStore *store) {
    Reader r = {.file = file, .read = read, .buf = malloc(BUFFER), .size = size, .pos = 64};
    if (!r.buf)
        return AUTH_NO_MEMORY;
    uint32_t result = verify_file(&r, store);
    free(r.buf);
    return result;
}

uint32_t auth_package(Bytes signature, const AuthStore *store, AuthPackage *digests) {
    *digests = (AuthPackage){0};
    uint32_t status = verify_message(signature, NULL, store, PACKAGE_FILE);
    if (status)
        return status;
    Message msg = {0};
    return message(signature, &msg, INDIRECT_DATA) && package_digests(msg.content, digests) ? 0 : (uint32_t)AUTH_BAD_MESSAGE;
}
