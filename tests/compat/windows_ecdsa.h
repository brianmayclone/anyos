// SPDX-License-Identifier: MIT
// ECDSA keys of CNG. The keys and signatures here come from OpenSSL.
#pragma once
API U BCryptGenerateKeyPair(Handle, Handle *, U, U);
API U BCryptFinalizeKeyPair(Handle, U);
API U BCryptExportKey(Handle, Handle, const W *, Byte *, U, U *, U);
API U BCryptImportKeyPair(Handle, Handle, const W *, Handle *, const Byte *, U, U);
API U BCryptSignHash(Handle, const void *, const Byte *, U, Byte *, U, U *, U);
API U BCryptVerifySignature(Handle, const void *, const Byte *, U, const Byte *, U, U);
API U BCryptDestroyKey(Handle);

static const struct {
    W name[12];
    U bits, bytes, digest;
    const char *key, *hash, *signature; // x, y and d; r and s
} ecdsa_vectors[] = {
    {L"ECDSA_P256", 256, 32, 32,
     "\xc4\x68\x8d\x34\x51\x68\x67\x9f\x79\xf0\x15\xa5\xd2\x5e\xbd\xbf\x7d\x53\x2b\xa9\xd3\x1f\xc3\x52"
     "\x4d\x93\xdd\x4a\xca\xa5\x69\x1b" "\x87\x64\xfe\xf1\x46\x8e\xc7\x95\xaa\x62\xcd\x27\xf0\x77\xeb\xc2\x3b\x2c\x27\x91\x1e\x0d\xe5\x27"
     "\xb2\x48\xb5\x6b\xf2\x65\x9e\x03" "\x00\x0f\xaa\x12\xcb\x61\xf1\x87\xb2\xb7\xca\xf3\x78\x96\xdd\xe9\x8b\x4c\x82\xb5\x44\x31\xa7\x3e"
     "\x4a\x87\x8f\x59\x0c\xf2\xd6\x3d",
     "\x98\xcb\x2e\x8a\x50\x5c\x85\x31\x2d\x99\x41\xe3\x39\x5c\x81\x88\x45\xca\xad\x4b\x73\xb9\xed\xf1"
     "\xed\x51\x5d\xa1\xbf\xc8\x66\xe9",
     "\x84\x6f\xc0\xfe\xbe\xd3\x71\x29\x00\x05\x95\xed\x37\xbb\x43\x38\xba\x64\x53\x11\xae\x2a\x5c\x73"
     "\xc2\x2d\x81\xdc\x86\x9e\x14\x16" "\x28\x16\x2b\xb8\xd0\x1e\x63\xe0\x54\x6d\x85\xde\xab\xa2\xa9\xcc\x71\xb0\x16\xeb\x20\xe6\x6d\x2b"
     "\x8c\x6d\x19\x3f\x15\x9a\xa3\xee"},
    {L"ECDSA_P384", 384, 48, 48,
     "\xd2\xe8\xc8\x48\xf4\x3f\x31\x2a\x8a\x2a\x76\x3f\xe6\x77\xa6\x4b\x3a\x79\x1c\x33\x59\x47\x2a\x24"
     "\x44\xc6\x1e\x40\x52\x6f\x7f\xef\x3d\x67\x41\xc8\x0d\x75\xdb\xe6\xe7\xdf\xf9\xa6\xe9\xf9\x75\xf7" "\xab\x9c\xe2\x05\xd1\x84\x98\xd3\x7e\xff\x16\x0d\x49\x67\x48\x4d\x42\x26\x43\xba\x17\x0c\x2d\xf0"
     "\xb5\x13\x00\x02\x41\xc1\xd5\x9b\x54\x4b\x93\x8e\xac\xe1\x26\x70\xb8\x8b\x36\x83\x52\xf7\x5b\x27" "\x00\x63\x34\xc2\xf7\x3f\xc8\x5b\x85\x48\x9d\x97\x1b\xa1\x7d\xd3\xfd\xb9\xa3\x56\xd1\x27\xa3\x6b"
     "\xf4\x85\x24\x10\xf2\x66\x60\x12\x10\xf8\x3b\x4f\xd4\x83\x5a\x37\xa7\xd2\x81\x72\x2b\xe0\x91\x0b",
     "\xfc\xa9\xcd\x79\x5b\x9e\x80\x99\x16\xce\xa8\x77\x33\x64\x22\x82\x61\xe7\x0a\xc1\xe3\x91\x02\xa8"
     "\xa8\x29\x32\x7b\xcf\xa7\xd5\x42\x9b\xc9\xb0\x46\x12\x71\x49\x48\xe3\xea\xf4\x9f\x48\xe5\x21\x78",
     "\x2d\x01\x1f\x48\xf9\xd2\x0f\xf6\x9e\x35\xe1\xcd\x0f\x0a\xea\x23\xe0\xd3\x1b\x30\xa6\xb1\x5c\x3a"
     "\xc6\x14\x74\x6b\x89\x21\xc5\xe1\xde\xdd\x1e\x7a\x56\x4f\xae\x94\x46\xa5\x6b\x4e\x4e\x04\x49\x86" "\xcb\x5e\xcd\x53\xd1\x8e\x86\x6f\x88\xef\x10\x11\xb5\x1e\x4e\x53\x96\xf2\x61\x5a\xdf\xbd\x02\x49"
     "\x78\xc8\x12\x05\x45\xc0\x00\xac\x54\x0a\xe7\xfd\xfc\x58\x6a\x06\xce\x8c\xd2\x3f\x4a\xef\x27\x6f"},
    {L"ECDSA_P521", 521, 66, 64,
     "\x01\x9f\x37\x52\xdf\x1b\xbb\xa9\x7f\xef\x73\x08\x48\xb2\x29\x10\x92\x6e\x72\x4f\xad\xe1\xf8\x46"
     "\xd9\xd0\x78\xe7\x16\x50\x7e\x83\xb0\xaa\x2b\xdc\x12\x6c\xfa\x7c\x4b\xd3\x1e\x07\x92\xd1\xad\x1b"
     "\xba\xfe\x34\x05\xf7\x99\xf3\xc4\xc5\x61\x92\x26\x08\xe7\x88\x3f\xa6\x46" "\x01\x4b\xbe\xa6\x20\xe0\xc9\x12\x42\x75\x26\xdb\x76\x30\x4b\x71\x50\x89\xe7\x1e\xc6\xe5\x97\xc0"
     "\x5c\x0c\x58\xbd\xbf\x0a\xbd\x05\x41\x23\xcf\xe9\xfb\x21\x81\xa1\x57\x66\x88\x3d\x91\xd7\xbc\x29"
     "\xac\x6b\xf0\xfe\xd0\xa4\xb3\x8c\x99\x2f\xa5\x5f\xfb\x59\xa4\x76\x0b\xee" "\x00\x00\x43\x17\x1f\xf8\x81\x39\x13\xc5\xf1\x70\x7d\x67\xe0\x89\x79\x23\x48\xf0\x86\x1b\xed\xcb"
     "\xd7\x6b\x6f\x6c\x13\xcc\x02\xf4\xdc\x41\x85\x63\x8d\x5a\xb6\x95\xc9\x72\x4f\xfd\x91\x3e\x9a\x0d"
     "\xea\x4a\x61\x03\xac\x34\x97\x1c\xe0\x77\x03\xc3\xb5\x90\x22\x26\xc1\x8b",
     "\x8d\x30\x90\xe5\x4c\x0d\x42\x39\x03\xdf\xcb\xc7\x01\xdb\x83\xa6\xed\x71\xc4\x9c\xdc\xec\x9e\x6c"
     "\x3b\x21\xea\xb7\xcc\x91\x0c\x23\xe2\x54\x12\x0a\x35\x05\x5a\x30\x7d\xf8\xbd\x0f\x2b\xa1\x94\x5f"
     "\x7d\x0f\x8f\x14\xac\x92\x29\x20\x5e\xe2\xb8\x6c\xa3\x54\xaf\xa6",
     "\x00\xd6\x7d\xb8\x61\x0b\x67\xd2\x1d\xb1\xb2\x8b\x63\x74\xf8\xdf\x13\xff\x90\x93\x20\x03\x7b\xa0"
     "\xfb\x80\xe2\xae\x6a\xd5\xf5\x6b\x2e\x76\x6b\xe3\x1b\x00\xd6\xdc\xcb\x00\x48\x92\xd2\x66\x5b\x68"
     "\x32\x85\x5f\x61\xb6\x97\x54\x7d\x39\xf4\xf6\xa2\x7d\x2e\x05\x06\xff\xd7" "\x00\xba\x56\xd0\x5e\xe6\xed\x15\xf4\xe6\xbe\xeb\x87\x5e\x0a\xa6\xbd\x52\x47\x2d\x80\x40\x88\xdf"
     "\x33\x40\x01\x68\x08\x84\x01\x93\x10\x0f\x10\xe4\xb0\xd1\x46\xd3\x21\x71\xe0\xcd\x03\xe9\x43\x66"
     "\x54\xdd\x94\x0a\x98\x93\x6e\xc1\xe5\x0f\x34\xc4\x2d\x1f\x96\x87\xb4\x64"},
};
static const W ecc_public[] = L"ECCPUBLICBLOB", ecc_private[] = L"ECCPRIVATEBLOB";

static int test_ecdsa(void) {
    static Byte blob[8 + 3 * 66], made[8 + 3 * 66], sig[132];
    for (U c = 0; c < 3; ++c) {
        U n = ecdsa_vectors[c].bytes, size = 0, value = 0, line = 100 + c * 40;
        const Byte *hash = (const Byte *)ecdsa_vectors[c].hash;
        Handle alg, key, second;
        if (BCryptOpenAlgorithmProvider(&alg, ecdsa_vectors[c].name, 0, 0)) return line;
        U head[2] = {0x31534345 + 0x02000000 * c, n};
        for (U i = 0; i < 8; ++i) blob[i] = ((Byte *)head)[i];
        for (U i = 0; i < 3 * n; ++i) blob[8 + i] = (Byte)ecdsa_vectors[c].key[i];
        // A public key checks the signature of another implementation.
        if (BCryptImportKeyPair(alg, 0, ecc_public, &key, blob, 8 + 2 * n, 0)) return line + 1;
        for (U i = 0; i < 2 * n; ++i) sig[i] = (Byte)ecdsa_vectors[c].signature[i];
        if (BCryptVerifySignature(key, 0, hash, ecdsa_vectors[c].digest, sig, 2 * n, 0)) return line + 2;
        sig[n + 5] ^= 1;
        if (BCryptVerifySignature(key, 0, hash, ecdsa_vectors[c].digest, sig, 2 * n, 0) != 0xc000a000)
            return line + 3;
        sig[n + 5] ^= 1;
        if (BCryptVerifySignature(key, 0, hash + 1, ecdsa_vectors[c].digest - 1, sig, 2 * n, 0) != 0xc000a000)
            return line + 4;
        if (BCryptVerifySignature(key, 0, hash, ecdsa_vectors[c].digest, sig, 2 * n - 1, 0) != 0xc000a000)
            return line + 5;
        // It cannot sign or show a private part.
        if (!BCryptSignHash(key, 0, hash, ecdsa_vectors[c].digest, sig, 2 * n, &size, 0)) return line + 6;
        if (!BCryptExportKey(key, 0, ecc_private, made, sizeof made, &size, 0)) return line + 7;
        // Properties of a key.
        if (BCryptGetProperty(key, L"KeyLength", &value, 4, &size, 0) || value != ecdsa_vectors[c].bits)
            return line + 8;
        if (BCryptGetProperty(key, L"SignatureLength", &value, 4, &size, 0) || value != 2 * n) return line + 9;
        if (BCryptDestroyKey(key) || BCryptDestroyKey(key) != 0xc0000008) return line + 10;
        // Wrong sizes, a point beside the curve and a foreign private part.
        if (BCryptImportKeyPair(alg, 0, ecc_public, &key, blob, 7 + 2 * n, 0) != 0xc0000206 || key) return line + 11;
        blob[8 + n] ^= 1;
        if (!BCryptImportKeyPair(alg, 0, ecc_public, &key, blob, 8 + 2 * n, 0) || key) return line + 12;
        blob[8 + n] ^= 1;
        blob[3] += 1;
        blob[8 + 3 * n - 1] ^= 1;
        if (!BCryptImportKeyPair(alg, 0, ecc_private, &key, blob, 8 + 3 * n, 0) || key) return line + 13;
        blob[8 + 3 * n - 1] ^= 1;
        if (BCryptImportKeyPair(alg, 0, ecc_private, &key, blob, 8 + 3 * n, 0)) return line + 14;
        blob[3] -= 1;
        if (BCryptExportKey(key, 0, ecc_private, made, sizeof made, &size, 0) || size != 8 + 3 * n) return line + 15;
        for (U i = 8; i < size; ++i) if (made[i] != blob[i]) return line + 16;
        size = 0;
        if (BCryptSignHash(key, 0, hash, ecdsa_vectors[c].digest, 0, 0, &size, 0) || size != 2 * n) return line + 17;
        if (BCryptSignHash(key, 0, hash, ecdsa_vectors[c].digest, sig, size - 1, &size, 0) != 0xc0000023)
            return line + 18;
        // A short hash and the usual one.
        for (U length = 20; length; length = length == 20 ? ecdsa_vectors[c].digest : 0)
            if (BCryptSignHash(key, 0, hash, length, sig, sizeof sig, &size, 0) || size != 2 * n ||
                BCryptVerifySignature(key, 0, hash, length, sig, size, 0)) return line + 19;
        if (BCryptDestroyKey(key)) return line + 20;
        // New keys are usable once they are complete, and differ.
        if (!BCryptGenerateKeyPair(alg, &key, 255, 0)) return line + 21;
        if (BCryptGenerateKeyPair(alg, &key, ecdsa_vectors[c].bits, 0) ||
            BCryptGenerateKeyPair(alg, &second, ecdsa_vectors[c].bits, 0)) return line + 22;
        if (!BCryptSignHash(key, 0, hash, 20, sig, sizeof sig, &size, 0) ||
            !BCryptExportKey(key, 0, ecc_public, made, sizeof made, &size, 0)) return line + 23;
        if (BCryptFinalizeKeyPair(key, 0) || BCryptFinalizeKeyPair(second, 0)) return line + 24;
        if (!BCryptFinalizeKeyPair(key, 0)) return line + 25;
        if (BCryptSignHash(key, 0, hash, ecdsa_vectors[c].digest, sig, sizeof sig, &size, 0)) return line + 26;
        if (BCryptVerifySignature(second, 0, hash, ecdsa_vectors[c].digest, sig, size, 0) != 0xc000a000)
            return line + 27;
        size = 0;
        if (BCryptExportKey(key, 0, ecc_public, 0, 0, &size, 0) || size != 8 + 2 * n) return line + 28;
        if (BCryptExportKey(key, 0, ecc_public, made, size - 1, &size, 0) != 0xc0000023) return line + 29;
        if (BCryptExportKey(key, 0, ecc_public, made, size, &size, 0)) return line + 30;
        if (BCryptDestroyKey(second) || BCryptImportKeyPair(alg, 0, ecc_public, &second, made, size, 0))
            return line + 31;
        if (BCryptVerifySignature(second, 0, hash, ecdsa_vectors[c].digest, sig, 2 * n, 0)) return line + 32;
        if (BCryptDestroyKey(key) || BCryptDestroyKey(second) || BCryptCloseAlgorithmProvider(alg, 0)) return line + 33;
        if (BCryptGenerateKeyPair(alg, &key, ecdsa_vectors[c].bits, 0) != 0xc0000008) return line + 34;
    }
    Handle hash, key;
    if (BCryptOpenAlgorithmProvider(&hash, L"SHA256", 0, 0) ||
        BCryptGenerateKeyPair(hash, &key, 256, 0) != 0xc00000bb || BCryptCloseAlgorithmProvider(hash, 0)) return 230;
    return 0;
}
