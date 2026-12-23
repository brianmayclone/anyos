// SPDX-License-Identifier: MIT
// Bounded PE certificate table and PKCS#7 SignedData metadata reader.
// This parses structure only. It never authenticates the file or a signer.
#pragma once
#include <stddef.h>
#include <stdint.h>

typedef struct {
    const uint8_t *p;
    uint32_t n;
} Bytes;

typedef struct {
    Bytes encoded, certificates, signers, content_id, content;
    uint32_t certificate_count, signer_count, version;
} SignedData;

typedef struct {
    Bytes issuer, serial, digest, encryption, hash, attributes, unauthenticated;
    uint32_t version;
} Signer;

static uint16_t le16(const uint8_t *p) { return p[0] | ((uint16_t)p[1] << 8); }
static uint32_t le32(const uint8_t *p) { return le16(p) | ((uint32_t)le16(p + 2) << 16); }

// Return the value and/or full encoding of one DER field. Reject
// indefinite, non-minimal and truncated lengths before advancing.
static int der(Bytes *input, unsigned tag, Bytes *value, Bytes *encoded) {
    if (input->n < 2 || !tag || (tag & 31) == 31 || input->p[0] != tag)
        return 0;
    uint32_t length = input->p[1], header = 2;
    if (length & 128) {
        uint32_t width = length & 127;
        if (!width || width > 4 || width > input->n - 2 || !input->p[2])
            return 0;
        length = 0;
        for (uint32_t i = 0; i < width; i++)
            length = (length << 8) | input->p[header++];
        if (length < 128)
            return 0;
    }
    if (length > input->n - header)
        return 0;
    if (value)
        *value = (Bytes){input->p + header, length};
    if (encoded)
        *encoded = (Bytes){input->p, header + length};
    input->p += header + length;
    input->n -= header + length;
    return 1;
}

static int oid(Bytes *input, Bytes *value) {
    if (!der(input, 6, value, NULL) || !value->n || value->n > 128)
        return 0;
    uint32_t v = 0;
    for (uint32_t i = 0; i < value->n; i++) {
        unsigned b = value->p[i];
        if ((!v && b == 128) || v > (UINT32_MAX >> 7))
            return 0;
        v = (v << 7) | (b & 127);
        if (!(b & 128))
            v = 0;
    }
    return !(value->p[value->n - 1] & 128);
}

static int equals_oid(Bytes value, const uint8_t *expected, size_t count) {
    if (value.n != count)
        return 0;
    for (size_t i = 0; i < count; i++)
        if (value.p[i] != expected[i])
            return 0;
    return 1;
}

static int algorithm(Bytes *input, Bytes *body) {
    Bytes fields, id;
    if (!der(input, 0x30, &fields, NULL))
        return 0;
    if (body)
        *body = fields;
    return oid(&fields, &id) && (!fields.n || (der(&fields, fields.p[0], NULL, NULL) && !fields.n));
}

static int attribute(Bytes *input, Bytes *id, Bytes *values) {
    Bytes fields;
    return der(input, 0x30, &fields, NULL) && oid(&fields, id) && der(&fields, 0x31, values, NULL) &&
           values->n && !fields.n;
}

static int attributes(Bytes *input, unsigned tag, Bytes *body) {
    *body = (Bytes){0};
    if (!input->n || input->p[0] != tag)
        return 1;
    if (!der(input, tag, body, NULL) || !body->n)
        return 0;
    Bytes fields = *body;
    unsigned count = 0;
    while (fields.n) {
        Bytes id, values;
        if (++count > 1024 || !attribute(&fields, &id, &values))
            return 0;
        unsigned entries = 0;
        while (values.n) {
            if (++entries > 1024 || !der(&values, values.p[0], NULL, NULL))
                return 0;
        }
    }
    return 1;
}

// A legacy SignerIdentifier may contain a negative serial number. Preserve
// the signed DER integer for the caller, including a required sign octet.
// As elsewhere in this reader, this is not certificate policy validation.
static int serial_number(Bytes *fields, Bytes *out) {
    if (!der(fields, 2, out, NULL) || !out->n)
        return 0;
    if (out->n == 1)
        return 1;
    return out->p[0] != ((out->p[1] & 128) ? 255 : 0);
}

static int signer_info(Bytes *input, Signer *s) {
    Bytes fields, version, issuer_serial;
    if (!der(input, 0x30, &fields, NULL) || !der(&fields, 2, &version, NULL) || version.n != 1 ||
        version.p[0] != 1)
        return 0;
    s->version = version.p[0];
    return der(&fields, 0x30, &issuer_serial, NULL) && der(&issuer_serial, 0x30, NULL, &s->issuer) &&
           serial_number(&issuer_serial, &s->serial) &&
           !issuer_serial.n && algorithm(&fields, &s->digest) && attributes(&fields, 0xa0, &s->attributes) &&
           algorithm(&fields, &s->encryption) && der(&fields, 4, &s->hash, NULL) && s->hash.n &&
           attributes(&fields, 0xa1, &s->unauthenticated) && !fields.n;
}

static int signed_data(Bytes input, int embedded, SignedData *out) {
    static const uint8_t pkcs7_signed[] = {42, 134, 72, 134, 247, 13, 1, 7, 2};
    static const uint8_t spc_indirect[] = {43, 6, 1, 4, 1, 130, 55, 2, 1, 4};
    Bytes outer, id, wrapper, fields, version, digests, content;
    if (!der(&input, 0x30, &outer, &out->encoded))
        return 0;
    // The PE attribute certificate entry can include alignment padding, and
    // signers also store messages alone with their padding.
    if (input.n > 7u)
        return 0;
    for (unsigned i = 0; i < input.n; i++)
        if (input.p[i])
            return 0;
    if (!oid(&outer, &id) || !equals_oid(id, pkcs7_signed, sizeof pkcs7_signed) ||
        !der(&outer, 0xa0, &wrapper, NULL) || outer.n || !der(&wrapper, 0x30, &fields, NULL) || wrapper.n ||
        !der(&fields, 2, &version, NULL) || version.n != 1 || !version.p[0] ||
        version.p[0] > (embedded ? 1 : 5) || !der(&fields, 0x31, &digests, NULL) || !digests.n)
        return 0;
    while (digests.n)
        if (!algorithm(&digests, NULL))
            return 0;
    if (!der(&fields, 0x30, &content, NULL) || !oid(&content, &id))
        return 0;
    out->version = version.p[0];
    out->content_id = id;
    out->content = content;
    if (embedded) {
        if (!equals_oid(id, spc_indirect, sizeof spc_indirect) || !der(&content, 0xa0, &wrapper, NULL) ||
            content.n || !der(&wrapper, 0x30, &content, NULL) || wrapper.n)
            return 0;
        Bytes digest, value;
        if (!der(&content, 0x30, NULL, NULL) || !der(&content, 0x30, &digest, NULL) || content.n ||
            !algorithm(&digest, NULL) || !der(&digest, 4, &value, NULL) || !value.n || digest.n)
            return 0;
    } else if (content.n && (!der(&content, 0xa0, NULL, NULL) || content.n))
        return 0;
    out->certificate_count = out->signer_count = 0;
    out->certificates = (Bytes){0};
    if (fields.n && fields.p[0] == 0xa0) {
        if (!der(&fields, 0xa0, &out->certificates, NULL))
            return 0;
        Bytes certificates = out->certificates;
        while (certificates.n) {
            Bytes certificate, bits;
            // CMS also allows attribute and other certificates here. They are
            // no X.509 certificates and stay out of the count.
            if (!embedded && certificates.p[0] >= 0xa1 && certificates.p[0] <= 0xa3) {
                if (!der(&certificates, certificates.p[0], NULL, NULL))
                    return 0;
                continue;
            }
            if (++out->certificate_count > 1024 || !der(&certificates, 0x30, &certificate, NULL) ||
                !der(&certificate, 0x30, NULL, NULL) || !algorithm(&certificate, NULL) ||
                !der(&certificate, 3, &bits, NULL) || bits.n < 2 || bits.p[0] > 7 || certificate.n)
                return 0;
        }
    }
    if (fields.n && fields.p[0] == 0xa1 && !der(&fields, 0xa1, NULL, NULL))
        return 0;
    if (!der(&fields, 0x31, &out->signers, NULL) || fields.n)
        return 0;
    Bytes signers = out->signers;
    while (signers.n) {
        Signer signer;
        if (++out->signer_count > 1024 || !signer_info(&signers, &signer))
            return 0;
    }
    return out->signer_count != 0;
}

static inline int pe_signed_data(Bytes image, SignedData *out) {
    if (image.n < 64 || le16(image.p) != 0x5a4d)
        return 0;
    uint32_t pe = le32(image.p + 60);
    if (pe < 64 || pe > image.n - 24 || le32(image.p + pe) != 0x4550)
        return 0;
    uint32_t length = le16(image.p + pe + 20), sections = le16(image.p + pe + 6);
    uint32_t start = pe + 24;
    if (length < 2 || length > image.n - start)
        return 0;
    const uint8_t *opt = image.p + start;
    unsigned magic = le16(opt);
    if (magic != 0x10b && magic != 0x20b)
        return 0;
    uint32_t directories = magic == 0x10b ? 96 : 112;
    if (length < directories + 40 || le32(opt + directories - 4) < 5)
        return 0;
    // Unlike every other PE directory, IMAGE_DIRECTORY_ENTRY_SECURITY
    // uses a file offset. Never follow an RVA into a mapped executable.
    uint32_t offset = le32(opt + directories + 32), size = le32(opt + directories + 36);
    if (!offset || (offset & 7) || size < 8 || offset > image.n || size > image.n - offset || !sections ||
        sections > 96 || start + length > offset || sections > (offset - start - length) / 40)
        return 0;
    for (uint32_t i = 0; i < sections; i++) {
        const uint8_t *s = opt + length + i * 40;
        uint32_t raw_size = le32(s + 16), raw = le32(s + 20);
        if (raw_size && (raw > offset || raw_size > offset - raw))
            return 0;
    }
    int found = 0;
    while (size) {
        if (size < 8)
            return 0;
        const uint8_t *entry = image.p + offset;
        uint32_t n = le32(entry);
        if (n < 8 || n > size || n > UINT32_MAX - 7)
            return 0;
        uint32_t padded = (n + 7) & ~7u;
        if (padded > size)
            return 0;
        if (!found && le16(entry + 4) == 0x200 && le16(entry + 6) == 2) {
            if (!signed_data((Bytes){entry + 8, n - 8}, 1, out))
                return 0;
            found = 1;
        }
        offset += padded;
        size -= padded;
    }
    return found;
}
