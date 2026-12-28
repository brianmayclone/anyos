# SPDX-License-Identifier: MIT
"""Link WXE's existing CNG hash and CBC APIs to the portable BearSSL units."""
EXPORTS = """
BCryptGenRandom BCryptOpenAlgorithmProvider BCryptCloseAlgorithmProvider
BCryptCreateHash BCryptDuplicateHash BCryptHashData BCryptFinishHash BCryptDestroyHash
BCryptHash BCryptDeriveKeyPBKDF2 BCryptGetProperty BCryptSetProperty BCryptGetFipsAlgorithmMode
BCryptGenerateSymmetricKey BCryptDecrypt BCryptDestroyKey
""".split()


def portable(source):
    # No ECDSA provider is linked on ARM64. Do not issue curve handles.
    source = source.replace('#include "bcrypt_ecdsa.h"', '''
enum { ECDSA_CURVES = 0 };
extern const u16 *const wxe_ecdsa_names[];
extern u32 wxe_ecdsa_bits(u32);
''').replace('wxe_ecdsa_key_curve(h)', '-1').replace('if (wxe_ecdsa_destroy(h)) return 0;', '')
    source = source.split('#include "capi.h"')[0].replace('#include "ncrypt.h"', '')
    return source


def build(work, src, cc, run, dll, select, source):
    root = src.parent.parent / 'third_party/bearssl'
    source = portable(source)
    select('security-bcrypt', ' '.join(EXPORTS), source)
    units = ['security-bcrypt']
    for name in ('hash/md5', 'hash/sha1', 'hash/sha2small', 'hash/sha2big',
                 'codec/dec32be', 'codec/dec32le', 'codec/dec64be',
                 'codec/enc32be', 'codec/enc32le', 'codec/enc64be',
                 'symcipher/aes_ct', 'symcipher/aes_ct_dec', 'symcipher/aes_ct_cbcdec'):
        obj = 'br-' + name.split('/')[-1]
        run(*cc, '-I', root / 'inc', '-I', root / 'src', '-I', work / 'security',
            root / 'src' / (name + '.c'), '-o', work / (obj + '.obj'))
        units.append(obj)
    dll('bcrypt', ' '.join(units), ' '.join(EXPORTS), ['advapi32', 'ntdll'])
