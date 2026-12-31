// SPDX-License-Identifier: MIT
// Certificate properties, names, object identifiers and the common X.509
// decoders. All of this is metadata and never evidence of trust.
enum { CERTIFICATE = 1, BASE64 = 2, NOT_FOUND = 0x80092004u, ASN1_CORRUPT = 0x80093103u };

// The bytes of a certificate in PEM or bare base64 form, 0 if it is neither.
static u32 base64(Bytes in, u8 *out) {
    u32 i = 0, bits = 0, value = 0, used = 0, padding = 0;
    static const char begin[] = "-----BEGIN ";
    while (i < in.n && in.p[i] <= 32) ++i;
    if (in.n - i > sizeof begin && !__builtin_memcmp(in.p + i, begin, sizeof begin - 1)) {
        while (i < in.n && in.p[i] != '\n') ++i;
    }
    for (; i < in.n; ++i) {
        u8 c = in.p[i];
        u32 v;
        if (c == '-') break;
        if (c == ' ' || c == '\t' || c == '\r' || c == '\n') continue;
        if (c == '=') {
            if (++padding > 2) return 0;
            continue;
        }
        if (c >= 'A' && c <= 'Z') v = c - 'A';
        else if (c >= 'a' && c <= 'z') v = c - 'a' + 26;
        else if (c >= '0' && c <= '9') v = c - '0' + 52;
        else if (c == '+') v = 62;
        else if (c == '/') v = 63;
        else return 0;
        if (padding) return 0;
        value = value << 6 | v;
        if ((bits += 6) >= 8) out[used++] = (u8)(value >> (bits -= 8));
    }
    return used;
}

int WIN(CryptQueryObject, 44) CryptQueryObject(u32 object_type, const void *input, u32 requested_content,
                                               u32 requested_format, u32 flags, u32 *encoding, u32 *content,
                                               u32 *format, uintptr_t *store, uintptr_t *message, const void **context) {
    if (store) *store = 0;
    if (message) *message = 0;
    if (context) *context = NULL;
    if (!input || (object_type != FILE_OBJECT && object_type != BLOB_OBJECT) || flags ||
        (store && store == message))
        return error(BAD_ARGUMENT);
    int binary = !!(requested_format & 1u << BINARY), text = !!(requested_format & 1u << BASE64);
    int single = !!(requested_content & 1u << CERTIFICATE);
    if (!(binary && (requested_content & (1u << SIGNED | 1u << EMBEDDED))) && !(single && (binary || text)))
        return error(NO_MATCH);
    Blob file = {0, NULL};
    const Blob *source = input;
    if (object_type == FILE_OBJECT) {
        u32 code = load_file(input, &file, 128 * 1024 * 1024u);
        if (code) {
            free(file.data);
            return error(code);
        }
        source = &file;
    }
    u32 kind = 0, form = BINARY, code = NO_MATCH;
    SignedData info;
    AuthCertificate cert;
    Bytes bytes = {source->data, source->count};
    u8 *decoded = NULL;
    if (bytes.p && bytes.n) {
        if (binary && (requested_content & 1u << EMBEDDED) && pe_signed_data(bytes, &info)) kind = EMBEDDED;
        else if (binary && (requested_content & 1u << SIGNED) && signed_data(bytes, 0, &info)) kind = SIGNED;
        else if (binary && single && bytes.n <= 65536 && certificate_metadata(bytes, &cert)) kind = CERTIFICATE;
        else if (text && single && bytes.n <= 131072) {
            decoded = malloc(bytes.n);
            u32 n = decoded ? base64(bytes, decoded) : 0;
            if (!decoded) code = NO_MEMORY;
            else if (n && n <= 65536 && certificate_metadata((Bytes){decoded, n}, &cert)) {
                bytes = (Bytes){decoded, n};
                kind = CERTIFICATE;
                form = BASE64;
            }
        }
    }
    int ok = 0;
    if (!kind) error(code);
    else if (kind == CERTIFICATE) {
        // A certificate alone has no message. Its store is a new memory store.
        uintptr_t memory = store ? CertOpenStore(2, 0, 0, 0, NULL) : 0;
        ok = !store || (memory && CertAddEncodedCertificateToStore(memory, 1, bytes.p, bytes.n, 4, NULL));
        if (ok && context) ok = !!(*context = CertCreateCertificateContext(1, bytes.p, bytes.n));
        if (ok && store) *store = memory;
        else if (memory) {
            u32 reason = GetLastError();
            CertCloseStore(memory, 0);
            error(reason);
        }
    } else {
        Object *obj = NULL;
        ok = 1;
        if (store || message) {
            obj = malloc(sizeof *obj);
            ok = obj ? save(obj, &info, kind == EMBEDDED) : error(NO_MEMORY);
            if (ok) ok = publish(obj, store, message, 0);
            else free(obj);
        }
    }
    free(decoded);
    free(file.data);
    if (!ok) return 0;
    if (encoding) *encoding = kind == CERTIFICATE ? 1 : ENCODING;
    if (content) *content = kind;
    if (format) *format = form;
    return 1;
}

// ---- Object identifiers
typedef struct {
    u32 size;
    const char *id;
    const u16 *name;
    u32 group, value;
    Blob extra;
    const u16 *hash, *key;
} OidInfo;
_Static_assert(sizeof(OidInfo) == (sizeof(void *) == 4 ? 36 : 64), "CRYPT_OID_INFO");
enum { G_HASH = 1, G_CIPHER, G_KEY, G_SIGN, G_RDN, G_ATTR, G_USAGE, };
#define CNG_ONLY 0xffffffffu
#define NO_PARAMETERS 0xfffffffeu
static const u32 rsa_sign[] = {0x2400, 0, 24}, dsa_sign[] = {0x2200, 0, 13};
#define OID(id, name, group, value) {sizeof(OidInfo), id, L##name, group, value, {0, NULL}, NULL, NULL}
#define ALG(id, name, group, value, cng) {sizeof(OidInfo), id, L##name, group, value, {0, NULL}, L##cng, NULL}
#define SIG(id, name, value, table, hash, key) \
    {sizeof(OidInfo), id, L##name, G_SIGN, value, {sizeof table, (u8 *)table}, L##hash, L##key}
#define ECS(id, name, hash) {sizeof(OidInfo), id, L##name, G_SIGN, CNG_ONLY, {0, NULL}, L##hash, L"ECDSA"}
static const OidInfo oids[] = {
    ALG("1.3.14.3.2.26", "sha1", G_HASH, 0x8004, "SHA1"),
    ALG("1.2.840.113549.2.5", "md5", G_HASH, 0x8003, "MD5"),
    ALG("2.16.840.1.101.3.4.2.1", "sha256", G_HASH, 0x800c, "SHA256"),
    ALG("2.16.840.1.101.3.4.2.2", "sha384", G_HASH, 0x800d, "SHA384"),
    ALG("2.16.840.1.101.3.4.2.3", "sha512", G_HASH, 0x800e, "SHA512"),
    ALG("1.3.14.3.2.7", "des", G_CIPHER, 0x6601, "DES"),
    ALG("1.2.840.113549.3.7", "3des", G_CIPHER, 0x6603, "3DES"),
    ALG("1.2.840.113549.3.2", "rc2", G_CIPHER, 0x6602, "RC2"),
    ALG("2.16.840.1.101.3.4.1.2", "aes128", G_CIPHER, 0x660e, "AES"),
    ALG("2.16.840.1.101.3.4.1.22", "aes192", G_CIPHER, 0x660f, "AES"),
    ALG("2.16.840.1.101.3.4.1.42", "aes256", G_CIPHER, 0x6610, "AES"),
    ALG("1.2.840.113549.1.1.1", "RSA", G_KEY, 0xa400, "RSA"),
    ALG("1.2.840.10040.4.1", "DSA", G_KEY, 0x2200, "DSA"),
    ALG("1.2.840.10045.2.1", "ECC", G_KEY, NO_PARAMETERS, "ECDSA"),
    ALG("1.2.840.10045.3.1.7", "nistP256", G_KEY, CNG_ONLY, "ECDSA_P256"),
    ALG("1.3.132.0.34", "nistP384", G_KEY, CNG_ONLY, "ECDSA_P384"),
    ALG("1.3.132.0.35", "nistP521", G_KEY, CNG_ONLY, "ECDSA_P521"),
    SIG("1.2.840.113549.1.1.5", "sha1RSA", 0x8004, rsa_sign, "SHA1", "RSA"),
    SIG("1.2.840.113549.1.1.4", "md5RSA", 0x8003, rsa_sign, "MD5", "RSA"),
    SIG("1.2.840.113549.1.1.11", "sha256RSA", 0x800c, rsa_sign, "SHA256", "RSA"),
    SIG("1.2.840.113549.1.1.12", "sha384RSA", 0x800d, rsa_sign, "SHA384", "RSA"),
    SIG("1.2.840.113549.1.1.13", "sha512RSA", 0x800e, rsa_sign, "SHA512", "RSA"),
    SIG("1.2.840.10040.4.3", "sha1DSA", 0x8004, dsa_sign, "SHA1", "DSA"),
    ECS("1.2.840.10045.4.3.2", "sha256ECDSA", "SHA256"),
    ECS("1.2.840.10045.4.3.3", "sha384ECDSA", "SHA384"),
    ECS("1.2.840.10045.4.3.4", "sha512ECDSA", "SHA512"),
    OID("2.5.4.3", "CN", G_RDN, 0), OID("2.5.4.7", "L", G_RDN, 0), OID("2.5.4.10", "O", G_RDN, 0),
    OID("2.5.4.11", "OU", G_RDN, 0), OID("1.2.840.113549.1.9.1", "E", G_RDN, 0),
    OID("2.5.4.6", "C", G_RDN, 0), OID("2.5.4.8", "S", G_RDN, 0), OID("2.5.4.9", "STREET", G_RDN, 0),
    OID("2.5.4.12", "T", G_RDN, 0), OID("2.5.4.42", "G", G_RDN, 0), OID("2.5.4.4", "SN", G_RDN, 0),
    OID("2.5.4.5", "SERIALNUMBER", G_RDN, 0), OID("0.9.2342.19200300.100.1.25", "DC", G_RDN, 0),
    OID("2.5.29.35", "Authority Key Identifier", G_ATTR, 0),
    OID("2.5.29.14", "Subject Key Identifier", G_ATTR, 0), OID("2.5.29.15", "Key Usage", G_ATTR, 0),
    OID("2.5.29.17", "Subject Alternative Name", G_ATTR, 0),
    OID("2.5.29.18", "Issuer Alternative Name", G_ATTR, 0),
    OID("2.5.29.19", "Basic Constraints", G_ATTR, 0),
    OID("2.5.29.31", "CRL Distribution Points", G_ATTR, 0),
    OID("2.5.29.32", "Certificate Policies", G_ATTR, 0),
    OID("2.5.29.37", "Enhanced Key Usage", G_ATTR, 0),
    OID("1.3.6.1.5.5.7.1.1", "Authority Information Access", G_ATTR, 0),
    OID("1.2.840.113549.1.7.1", "PKCS 7 Data", G_ATTR, 0),
    OID("1.2.840.113549.1.7.2", "PKCS 7 Signed", G_ATTR, 0),
    OID("1.2.840.113549.1.7.3", "PKCS 7 Enveloped", G_ATTR, 0),
    OID("1.2.840.113549.1.9.3", "Content Type", G_ATTR, 0),
    OID("1.2.840.113549.1.9.4", "Message Digest", G_ATTR, 0),
    OID("1.2.840.113549.1.9.5", "Signing Time", G_ATTR, 0),
    OID("1.2.840.113549.1.9.6", "Counter Sign", G_ATTR, 0),
    OID("1.3.6.1.5.5.7.3.1", "Server Authentication", G_USAGE, 0),
    OID("1.3.6.1.5.5.7.3.2", "Client Authentication", G_USAGE, 0),
    OID("1.3.6.1.5.5.7.3.3", "Code Signing", G_USAGE, 0),
    OID("1.3.6.1.5.5.7.3.4", "Secure Email", G_USAGE, 0),
    OID("1.3.6.1.5.5.7.3.8", "Time Stamping", G_USAGE, 0),
    OID("1.3.6.1.5.5.7.3.9", "OCSP Signing", G_USAGE, 0),
    OID("1.3.6.1.4.1.311.10.3.6", "Windows System Component Verification", G_USAGE, 0),
    OID("1.3.6.1.4.1.311.10.3.13", "Lifetime Signing", G_USAGE, 0),
};

static int same_text(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int same_wide(const u16 *a, const u16 *b) {
    for (;; ++a, ++b) {
        u16 x = *a, y = *b;
        if (x >= 'A' && x <= 'Z') x += 32;
        if (y >= 'A' && y <= 'Z') y += 32;
        if (x != y) return 0;
        if (!x) return 1;
    }
}

typedef const OidInfo *OidPointer;
OidPointer WIN(CryptFindOIDInfo, 12) CryptFindOIDInfo(u32 type, const void *key, u32 group) {
    group &= 0xffff; // The rest limits a directory search that never happens.
    if (!key) return NULL;
    for (u32 i = 0; i < sizeof oids / sizeof *oids; ++i) {
        const OidInfo *o = &oids[i];
        const u32 *ids = key;
        const u16 *const *names = key;
        if (group && group != o->group) continue;
        switch (type & 0xff) {
        case 1: if (same_text(o->id, key)) return o; break;
        case 2: if (same_wide(o->name, key)) return o; break;
        case 3: if (o->group < G_SIGN && o->value < NO_PARAMETERS && o->value == *ids) return o; break;
        case 4: if (o->group == G_SIGN && o->extra.count && o->value == ids[0] &&
                    *(const u32 *)o->extra.data == ids[1]) return o;
                break;
        case 5: if (o->group < G_SIGN && same_wide(o->hash, key)) return o; break;
        case 6: if (o->group == G_SIGN && names[0] && names[1] && same_wide(o->hash, names[0]) &&
                    same_wide(o->key, names[1])) return o;
                break;
        }
    }
    return NULL;
}

// ---- Properties
static int extension(const AuthCertificate *cert, u8 number, Bytes *value) {
    Bytes list = cert->extensions, item, id;
    while (list.n) {
        if (!der(&list, 0x30, &item, NULL) || !oid(&item, &id)) return 0;
        if (id.n != 3 || id.p[0] != 85 || id.p[1] != 29 || id.p[2] != number) continue;
        return (!item.n || *item.p != 1 || der(&item, 1, NULL, NULL)) && der(&item, 4, value, NULL);
    }
    return 0;
}

static u32 digest(const br_hash_class *kind, Bytes in, u8 *out) {
    br_hash_compat_context c;
    kind->init(&c.vtable);
    kind->update(&c.vtable, in.p, in.n);
    kind->out(&c.vtable, out);
    return kind->desc >> BR_HASHDESC_OUT_OFF & BR_HASHDESC_OUT_MASK;
}

int WIN(CertGetCertificateContextProperty, 16)
CertGetCertificateContextProperty(ContextPointer context, u32 id, void *buffer, u32 *size) {
    AuthCertificate cert;
    if (!context || !size || !certificate_metadata((Bytes){context->encoded, context->size}, &cert))
        return error(BAD_ARGUMENT);
    u8 bytes[64];
    u32 n = 0;
    Bytes value, key, alg;
    switch (id) {
    case 3: n = digest(&br_sha1_vtable, cert.encoded, bytes); break;
    case 4: n = digest(&br_md5_vtable, cert.encoded, bytes); break;
    case 107: n = digest(&br_sha256_vtable, cert.encoded, bytes); break;
    case 20: // The extension, or the SHA-1 hash of the encoded public key.
        if (extension(&cert, 14, &value) && der(&value, 4, &key, NULL) && !value.n && key.n <= sizeof bytes) {
            memcpy(bytes, key.p, n = key.n);
        } else {
            key = cert.public_key;
            if (!algorithm(&key, &alg) || !der(&key, 3, &value, NULL) || value.n < 2) return error(BAD_MSG);
            n = digest(&br_sha1_vtable, (Bytes){value.p + 1, value.n - 1}, bytes);
        }
        break;
    default: return error(NOT_FOUND); // Nothing has set it.
    }
    u32 room = *size;
    *size = n;
    if (!buffer) return 1;
    if (room < n) return error(MORE_DATA);
    memcpy(buffer, bytes, n);
    return 1;
}

int WIN(CertVerifyTimeValidity, 8) CertVerifyTimeValidity(const WxeFileTime *at, const CertInfo *info) {
    extern void __stdcall GetSystemTimeAsFileTime(WxeFileTime *);
    WxeFileTime now;
    if (!at) GetSystemTimeAsFileTime(&now), at = &now;
#define TICKS(t) ((uint64_t)(t).high << 32 | (t).low)
    return TICKS(*at) < TICKS(info->start) ? -1 : TICKS(*at) > TICKS(info->end);
}

// ---- Names
static int name_part(Text *out, Bytes name, const u8 *want, u32 count) {
    Bytes list, set, pair, id, value;
    if (!der(&name, 0x30, &list, NULL)) return 0;
    while (list.n) {
        if (!der(&list, 0x31, &set, NULL)) return 0;
        while (set.n) {
            if (!der(&set, 0x30, &pair, NULL) || !oid(&pair, &id) || !pair.n) return 0;
            if (want && !equals_oid(id, want, count)) continue;
            u8 tag = *pair.p;
            return der(&pair, tag, &value, NULL) && rdn_value(out, 0x10000000u, tag, value);
        }
    }
    return 0;
}
static int alternative(Text *out, const AuthCertificate *cert, int issuer, u8 tag) {
    Bytes value, list, item;
    if (!extension(cert, issuer ? 18 : 17, &value) || !der(&value, 0x30, &list, NULL)) return 0;
    while (list.n) {
        u8 have = *list.p;
        if (!der(&list, have, &item, NULL)) return 0;
        if (have == tag) return rdn_value(out, 0x10000000u, 0x16, item);
    }
    return 0;
}

u32 WIN(CertGetNameStringW, 24)
CertGetNameStringW(ContextPointer context, u32 type, u32 flags, const void *extra, u16 *buffer, u32 capacity) {
    static const u8 cn[] = {85, 4, 3}, ou[] = {85, 4, 11}, o[] = {85, 4, 10};
    static const u8 mail[] = {42, 134, 72, 134, 247, 13, 1, 9, 1};
    AuthCertificate cert;
    Text text = {buffer, buffer ? capacity : 0, 0};
    int found = 0, issuer = flags & 1;
    if (context && certificate_metadata((Bytes){context->encoded, context->size}, &cert)) {
        Bytes name = issuer ? cert.issuer : cert.subject;
        u8 id[64];
        u32 n;
        switch (type) {
        case 1: found = alternative(&text, &cert, issuer, 0x81) || name_part(&text, name, mail, sizeof mail); break;
        case 2: {
            Blob blob = {name.n, (u8 *)name.p};
            return CertNameToStrW(1, &blob, extra ? *(const u32 *)extra : 3, buffer, buffer ? capacity : 0);
        }
        case 3: found = extra && (n = parse_oid(extra, id, sizeof id)) && name_part(&text, name, id, n); break;
        case 4:
        case 5:
            found = name_part(&text, name, cn, sizeof cn) || name_part(&text, name, ou, sizeof ou) ||
                    name_part(&text, name, o, sizeof o) || name_part(&text, name, mail, sizeof mail) ||
                    alternative(&text, &cert, issuer, 0x81) || name_part(&text, name, NULL, 0);
            break;
        case 6: found = alternative(&text, &cert, issuer, 0x82) || name_part(&text, name, cn, sizeof cn); break;
        case 7: found = alternative(&text, &cert, issuer, 0x86); break;
        }
    }
    if (!found) {
        text.count = 0;
        error(NOT_FOUND);
    }
    append(&text, 0);
    if (buffer && capacity && text.count > capacity) {
        buffer[capacity - 1] = 0;
        return capacity;
    }
    return text.count;
}
u32 WIN(CertGetNameStringA, 24)
CertGetNameStringA(ContextPointer context, u32 type, u32 flags, const void *extra, char *buffer, u32 capacity) {
    u32 count = CertGetNameStringW(context, type, flags, extra, NULL, 0);
    u16 *wide = malloc(count * sizeof *wide);
    if (!wide) {
        SetLastError(8);
        if (buffer && capacity) *buffer = 0;
        return 1;
    }
    CertGetNameStringW(context, type, flags, extra, wide, count);
    int need = WideCharToMultiByte(0, 0, wide, -1, NULL, 0, NULL, NULL);
    if (buffer && capacity) {
        if ((u32)need > capacity) {
            wide[capacity - 1] = 0; // a name in ASCII fits now
            need = capacity;
        }
        if (!WideCharToMultiByte(0, 0, wide, -1, buffer, capacity, NULL, NULL)) *buffer = 0;
    }
    free(wide);
    return need;
}

u32 WIN(CertGetNameStringA, 24)
CertGetNameStringA(ContextPointer context, u32 type, u32 flags, const void *extra, char *buffer, u32 capacity) {
    extern int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
    extern void free(void *);
    u32 units = CertGetNameStringW(context, type, flags, extra, NULL, 0), bytes = 0;
    u16 *wide = malloc(units * sizeof *wide);
    char *text = NULL;
    if (wide && CertGetNameStringW(context, type, flags, extra, wide, units) == units &&
        (bytes = (u32)WideCharToMultiByte(0, 0, wide, (int)units, NULL, 0, NULL, NULL)) && buffer && capacity &&
        (text = malloc(bytes)))
        WideCharToMultiByte(0, 0, wide, (int)units, text, (int)bytes, NULL, NULL);
    free(wide);
    if (!buffer || !capacity) return bytes ? bytes : 1;
    // No name is an empty text. One that is too long is cut.
    u32 n = !text ? 1 : bytes < capacity ? bytes : capacity;
    if (text) memcpy(buffer, text, n);
    buffer[n - 1] = 0;
    free(text);
    return n;
}

// ---- Search
static int contains(const u16 *text, const u16 *part) {
    for (; *text; ++text) {
        const u16 *a = text, *b = part;
        for (; *b; ++a, ++b) {
            u16 x = *a, y = *b;
            if (x >= 'A' && x <= 'Z') x += 32;
            if (y >= 'A' && y <= 'Z') y += 32;
            if (x != y) break;
        }
        if (!*b) return 1;
    }
    return !*part;
}
ContextPointer WIN(CertFindCertificateInStore, 24)
CertFindCertificateInStore(uintptr_t store, u32 encoding, u32 flags, u32 type, const void *value, ContextPointer previous) {
    (void)encoding;
    const Blob *blob = value;
    const CertInfo *want = value;
    const WxeCertContext *existing = value;
    int known = !type || type == 0x10000 || type == 0x20007 || type == 0x20004 || type == 0x80007 ||
                type == 0x80004 || type == 0xb0000 || type == 0xd0000 || type == 0xf0000;
    if (!known || flags || (type && !value)) {
        if (previous) CertFreeCertificateContext(previous);
        error(known ? BAD_ARGUMENT : 50);
        return NULL;
    }
    ContextPointer c = previous;
    while ((c = CertEnumCertificatesInStore(store, c))) {
        const CertInfo *have = c->info;
        u8 bytes[64];
        u32 n = sizeof bytes;
        int match = 0;
#define SAME(a, b) ((a).count == (b).count && !__builtin_memcmp((a).data, (b).data, (a).count))
        switch (type) {
        case 0: match = 1; break;
        case 0x10000:
        case 0xf0000: // CERT_FIND_SHA1_HASH and CERT_FIND_KEY_IDENTIFIER
            match = CertGetCertificateContextProperty(c, type == 0x10000 ? 3 : 20, bytes, &n) &&
                    n == blob->count && !__builtin_memcmp(bytes, blob->data, n);
            break;
        case 0x20007: match = SAME(have->subject, *blob); break;
        case 0x20004: match = SAME(have->issuer, *blob); break;
        case 0x80007:
        case 0x80004: {
            const Blob *name = type == 0x80007 ? &have->subject : &have->issuer;
            u32 count = CertNameToStrW(1, name, 1, NULL, 0);
            u16 *text = count ? malloc(count * 2) : NULL;
            if (text) match = CertNameToStrW(1, name, 1, text, count) == count && contains(text, value);
            free(text);
            break;
        }
        case 0xb0000: match = SAME(have->issuer, want->issuer) && SAME(have->serial, want->serial); break;
        case 0xd0000: match = c->size == existing->size && !__builtin_memcmp(c->encoded, existing->encoded, c->size); break;
        }
        if (match) return c;
    }
    return NULL; // CRYPT_E_NOT_FOUND from the enumeration
}

static int same_name(Bytes a, Bytes b) { return a.n == b.n && !__builtin_memcmp(a.p, b.p, a.n); }
extern int wxe_code_issued(const AuthCertificate *, const AuthCertificate *);
// The issuer of a certificate in a store. The caller names what to check, and
// the flags that stay are the checks that failed.
ContextPointer WIN(CertGetIssuerCertificateFromStore, 16)
CertGetIssuerCertificateFromStore(uintptr_t store, ContextPointer subject, ContextPointer previous, u32 *flags) {
    enum { SIGNATURE = 1, TIME = 2, REVOCATION = 4, NO_LIST = 0x10000 };
    AuthCertificate own, other;
    int known = subject && flags && !(*flags & ~(SIGNATURE | TIME | REVOCATION));
    if (!known || !wxe_certificate_metadata((Bytes){subject->encoded, subject->size}, &own)) {
        if (previous) CertFreeCertificateContext(previous);
        error(87);
        return NULL;
    }
    int self = same_name(own.issuer, own.subject);
    ContextPointer c = self ? NULL : previous;
    if (self && previous) CertFreeCertificateContext(previous);
    while (!self && (c = CertEnumCertificatesInStore(store, c)))
        if (wxe_certificate_metadata((Bytes){c->encoded, c->size}, &other) && same_name(other.subject, own.issuer)) break;
    if (!self && !c) return NULL; // CRYPT_E_NOT_FOUND from the enumeration
    if (self) other = own;
    if ((*flags & SIGNATURE) && wxe_code_issued(&own, &other)) *flags &= ~SIGNATURE;
    if ((*flags & TIME) && !CertVerifyTimeValidity(NULL, subject->info)) *flags &= ~TIME;
    // Stores hold no revocation lists here.
    if (*flags & REVOCATION) *flags = (*flags & ~REVOCATION) | NO_LIST;
    if (self) error(0x80092007u); // CRYPT_E_SELF_SIGNED
    return c;
}

// ---- Decoders
static u32 decoder(const char *type) {
    static const struct { const char *id; u32 kind; } known[] = {
        {"2.5.29.14", 25}, {"2.5.29.15", 14}, {"2.5.29.19", 15}, {"2.5.29.37", 36}};
    if ((uintptr_t)type <= 0xffff) {
        u32 kind = (u32)(uintptr_t)type;
        return kind == 14 || kind == 15 || kind == 19 || kind == 25 || kind == 36 || kind == 72 ? kind : 0;
    }
    for (u32 i = 0; i < sizeof known / sizeof *known; ++i)
        if (same_text(type, known[i].id)) return known[i].kind;
    return 0;
}

static int small_number(Bytes *in, u32 *out) {
    Bytes v;
    if (!der(in, 2, &v, NULL) || !v.n || (*v.p & 128) || v.n > 5 || (v.n == 5 && *v.p)) return 0;
    *out = 0;
    for (u32 i = 0; i < v.n; ++i) *out = *out << 8 | v.p[i];
    return 1;
}

static int put_decoded(Buffer *b, u32 kind, Bytes in) {
    Bytes list, item;
    switch (kind) {
    case 14: { // CRYPT_BIT_BLOB
        BitBlob *out = reserve(b, sizeof *out);
        if (!der(&in, 3, &item, NULL) || in.n || !item.n || *item.p > 7 || (item.n == 1 && *item.p)) return 0;
        if (out) out->unused = *item.p;
        put_blob(b, out ? &out->bytes : NULL, (Bytes){item.p + 1, item.n - 1}, 0);
        return 1;
    }
    case 15: { // CERT_BASIC_CONSTRAINTS2_INFO
        u32 value[3] = {0}, *out = reserve(b, sizeof value);
        if (!der(&in, 0x30, &list, NULL) || in.n) return 0;
        if (list.n && *list.p == 1) {
            if (!der(&list, 1, &item, NULL) || item.n != 1) return 0;
            value[0] = !!*item.p;
        }
        if (list.n) {
            if (!small_number(&list, &value[2]) || list.n) return 0;
            value[1] = 1;
        }
        if (out) memcpy(out, value, sizeof value);
        return 1;
    }
    case 19: { // PUBLICKEYSTRUC, RSAPUBKEY and the modulus, least byte first
        u32 exponent;
        if (!der(&in, 0x30, &list, NULL) || in.n || !der(&list, 2, &item, NULL) ||
            !small_number(&list, &exponent) || list.n) return 0;
        if (item.n > 1 && !*item.p) ++item.p, --item.n;
        if (!item.n || item.n > 2048) return 0;
        u32 top = 32 - __builtin_clz(*item.p | 1);
        u8 *out = reserve(b, 20 + item.n);
        if (out) {
            u32 head[5] = {0x206, 0xa400, 0x31415352, (item.n - 1) * 8 + top, exponent};
            memcpy(out, head, sizeof head);
            for (u32 i = 0; i < item.n; ++i) out[20 + i] = item.p[item.n - 1 - i];
        }
        return 1;
    }
    case 72: { // CNG_RSA_PUBLIC_KEY_BLOB, most significant byte first
        Bytes exponent;
        if (!der(&in, 0x30, &list, NULL) || in.n || !der(&list, 2, &item, NULL) ||
            !der(&list, 2, &exponent, NULL) || list.n) return 0;
        while (item.n > 1 && !*item.p) ++item.p, --item.n;
        while (exponent.n > 1 && !*exponent.p) ++exponent.p, --exponent.n;
        if (!item.n || item.n > 2048 || !exponent.n || exponent.n > 8) return 0;
        u8 *out = reserve(b, 24 + exponent.n + item.n);
        if (out) {
            u32 top = 32 - __builtin_clz(*item.p | 1);
            u32 head[6] = {0x31415352, (item.n - 1) * 8 + top, exponent.n, item.n, 0, 0};
            memcpy(out, head, sizeof head);
            memcpy(out + 24, exponent.p, exponent.n);
            memcpy(out + 24 + exponent.n, item.p, item.n);
        }
        return 1;
    }
    case 25: { // CRYPT_DATA_BLOB
        Blob *out = reserve(b, sizeof *out);
        if (!der(&in, 4, &item, NULL) || in.n) return 0;
        put_blob(b, out, item, 0);
        return 1;
    }
    case 36: { // CERT_ENHKEY_USAGE
        typedef struct { u32 count; char **list; } Usage;
        Usage *out = reserve(b, sizeof *out);
        if (!der(&in, 0x30, &list, NULL) || in.n) return 0;
        u32 count = 0;
        for (Bytes rest = list; rest.n; ++count)
            if (!oid(&rest, &item)) return 0;
        char **names = reserve(b, count * sizeof *names);
        if (out) *out = (Usage){count, names};
        for (u32 i = 0; i < count; ++i) {
            oid(&list, &item);
            char *name = put_oid(b, item);
            if (names) names[i] = name;
        }
        return 1;
    }
    }
    return 0;
}
