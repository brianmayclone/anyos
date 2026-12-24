// SPDX-License-Identifier: MIT
// CryptProtectData and CryptProtectMemory in PE32 and PE32+. Each program
// leaves a sealed file for the other width and reads the one it finds, so
// run both twice. Exits with 0, with 1 if there was no file yet, or with the
// line of the failed check.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { U n; uint8_t *p; } Blob;
#define API __declspec(dllimport) __stdcall
API void ExitProcess(U);
API U GetLastError(void);
API void *LocalFree(void *);
API H CreateFileW(const W *, U, U, void *, U, U, H);
API int ReadFile(H, void *, U, U *, void *);
API int WriteFile(H, const void *, U, U *, void *);
API int CloseHandle(H);
API int CryptProtectData(const Blob *, const W *, const Blob *, void *, void *, U, Blob *);
API int CryptUnprotectData(const Blob *, W **, const Blob *, void *, void *, U, Blob *);
API int CryptProtectMemory(void *, U, U);
API int CryptUnprotectMemory(void *, U, U);
#define CHECK(c) do { if (!(c)) ExitProcess(__LINE__); } while (0)
#ifdef _M_IX86
static const W mine[] = L"C:\\Users\\wxe-sealed-32", other[] = L"C:\\Users\\wxe-sealed-64";
#else
static const W mine[] = L"C:\\Users\\wxe-sealed-64", other[] = L"C:\\Users\\wxe-sealed-32";
#endif
static uint8_t text[] = "a secret of thirty-two bytes....", salt[] = {1, 2, 3}, file[1024];

static int equal(const Blob *plain) {
    if (plain->n != sizeof text) return 0;
    for (U i = 0; i < sizeof text; ++i) if (plain->p[i] != text[i]) return 0;
    return 1;
}
void mainCRTStartup(void) {
    Blob in = {sizeof text, text}, entropy = {sizeof salt, salt}, out, plain;
    W *name;
    for (U machine = 0; machine <= 4; machine += 4) {
        CHECK(CryptProtectData(&in, L"label", &entropy, 0, 0, machine | 1, &out) && out.n > in.n);
        CHECK(CryptUnprotectData(&out, &name, &entropy, 0, 0, 1, &plain) && equal(&plain) && name[0] == 'l' && name[4] == 'l' && !name[5]);
        LocalFree(name);
        LocalFree(plain.p);
        CHECK(!CryptUnprotectData(&out, 0, 0, 0, 0, 1, &plain) && GetLastError() == 13);
        out.p[out.n / 2] ^= 1;
        CHECK(!CryptUnprotectData(&out, 0, &entropy, 0, 0, 1, &plain) && GetLastError() == 13);
        out.p[out.n / 2] ^= 1;
        if (!machine) LocalFree(out.p);
    }
    U n;
    H h = CreateFileW(mine, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(h != UINTPTR_MAX && WriteFile(h, out.p, out.n, &n, 0) && n == out.n && CloseHandle(h));
    static const uint8_t before[16] = "sixteen letters";
    uint8_t block[16];
    for (U scope = 0; scope < 3; ++scope) {
        U changed = 0;
        for (U i = 0; i < 16; ++i) block[i] = before[i];
        CHECK(CryptProtectMemory(block, 16, scope));
        for (U i = 0; i < 16; ++i) changed |= block[i] ^ before[i];
        CHECK(changed && CryptUnprotectMemory(block, 16, scope));
        for (U i = 0; i < 16; ++i) CHECK(block[i] == before[i]);
    }
    h = CreateFileW(other, 0x80000000, 1, 0, 3, 0, 0);
    if (h == UINTPTR_MAX) ExitProcess(1);
    CHECK(ReadFile(h, file, sizeof file, &n, 0) && CloseHandle(h));
    Blob sealed = {n, file};
    CHECK(CryptUnprotectData(&sealed, 0, &entropy, 0, 0, 1, &plain) && equal(&plain));
    ExitProcess(0);
}
