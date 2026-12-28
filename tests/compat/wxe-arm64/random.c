// SPDX-License-Identifier: MIT
// Exercise both DLL entry points across the kernel's 256-byte draw limit.
typedef unsigned U32;
#define IMPORT __declspec(dllimport)
#include <stdint.h>
#include <stddef.h>
typedef unsigned U;
typedef uint16_t W;
typedef unsigned char Byte;
typedef uintptr_t Handle;
#define API IMPORT
#include "../windows_bcrypt.h"

API U BCryptSetProperty(Handle, const W *, const void *, U, U);
API U BCryptGenerateSymmetricKey(Handle, Handle *, void *, U, const Byte *, U, U);
API U BCryptDecrypt(Handle, const Byte *, U, void *, Byte *, U, Byte *, U, U *, U);
API U BCryptDestroyKey(Handle);
static int test_cng64(void) {
    // NIST SP 800-38A, F.2.2, AES-128-CBC block 1.
    static const Byte secret[] = {0x2b,0x7e,0x15,0x16,0x28,0xae,0xd2,0xa6,
                                  0xab,0xf7,0x15,0x88,0x09,0xcf,0x4f,0x3c};
    static const Byte input[] = {0x76,0x49,0xab,0xac,0x81,0x19,0xb2,0x46,
                                 0xce,0xe9,0x8e,0x9b,0x12,0xe9,0x19,0x7d};
    static const Byte plain[] = {0x6b,0xc1,0xbe,0xe2,0x2e,0x40,0x9f,0x96,
                                 0xe9,0x3d,0x7e,0x11,0x73,0x93,0x17,0x2a};
    Byte iv[16], out[16] = {123}, object[512];
    Handle algorithm, key;
    U n = 456, bytes = 0;
    for (U i = 0; i < 16; ++i) iv[i] = (Byte)i;
    if (BCryptOpenAlgorithmProvider(&algorithm, L"AES", NULL, 0) ||
        BCryptSetProperty(algorithm, L"ChainingMode", L"ChainingModeGCM", 32, 0) != 0xc00000bb ||
        BCryptSetProperty(algorithm, L"ChainingMode", L"ChainingModeCBC", 32, 0) ||
        BCryptGetProperty(algorithm, L"ObjectLength", &bytes, 4, &n, 0) ||
        !bytes || bytes > sizeof object || n != 4 ||
        BCryptGenerateSymmetricKey(algorithm, &key, object, bytes, secret, 16, 0) ||
        BCryptCloseAlgorithmProvider(algorithm, 0)) return 220;
    if (BCryptDecrypt(key, input, 16, NULL, iv, 16, NULL, 0, &n, 0) || n != 16 ||
        BCryptDecrypt(key, input, 16, NULL, iv, 16, out, 15, &n, 0) != 0xc0000023 ||
        out[0] != 123 || iv[0] || BCryptDecrypt(key, input, 16, NULL, iv, 16, out, 16, &n, 0) ||
        n != 16 || BCryptDestroyKey(key) || BCryptDestroyKey(key) != 0xc0000008)
        return 222;
    for (U i = 0; i < 16; ++i)
        if (out[i] != plain[i] || iv[i] != input[i]) return 223;
    return 0;
}

IMPORT int CryptAcquireContextW(Handle *, const W *, const W *, U32, U32);
IMPORT int CryptGenRandom(Handle, U32, void *);
IMPORT int CryptReleaseContext(Handle, U32);
IMPORT unsigned char SystemFunction036(void *, U32);
IMPORT __declspec(noreturn) void ExitProcess(U32);

void mainCRTStartup(void) {
    static unsigned char first[529], second[529];
    first[528] = second[528] = 0xa5;
    if (BCryptGenRandom(0, first, 528, 2)) ExitProcess(61);
    if (!SystemFunction036(second, 528)) ExitProcess(62);
    if (first[528] != 0xa5 || second[528] != 0xa5) ExitProcess(63);
    for (U32 offset = 0; offset < 528; offset += 256) {
        U32 a = 0, b = 0, different = 0;
        for (U32 i = offset; i < offset + 256 && i < 528; ++i) {
            a |= first[i];
            b |= second[i];
            different |= first[i] ^ second[i];
        }
        if (!a || !b || !different) ExitProcess(64);
    }
    if (BCryptGenRandom(0x81, second, 32, 0)) ExitProcess(65);
    if (BCryptGenRandom(1, first, 32, 2) != 0xc000000d ||
        BCryptGenRandom(0, first, 32, 0) != 0xc0000008 ||
        SystemFunction036(0, 1)) ExitProcess(66);
    Handle provider;
    if (!CryptAcquireContextW(&provider, NULL, NULL, 1, 0xf0000000) ||
        !CryptGenRandom(provider, 528, second) || second[528] != 0xa5 ||
        !CryptReleaseContext(provider, 0) || CryptGenRandom(provider, 1, second)) ExitProcess(67);
    int status = test_bcrypt();
    if (!status) status = test_cng64();
    ExitProcess(status ? status : 42);
}
