// SPDX-License-Identifier: MIT
// CryptProtectData and the credential store. Exit code 0 means success, any
// other number names the failed check. With "read" as argument the program
// only looks for what an earlier run stored: 200 kept, 201 session entry is
// still there, 202 nothing is readable.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define IMPORT __declspec(dllimport)
IMPORT void __stdcall ExitProcess(U);
IMPORT U __stdcall GetLastError(void);
IMPORT const W *__stdcall GetCommandLineW(void);
IMPORT void *__stdcall LocalFree(void *);
IMPORT uintptr_t __stdcall CreateFileW(const W *, U, U, void *, U, U, uintptr_t);
IMPORT int __stdcall ReadFile(uintptr_t, void *, U, U *, void *);
IMPORT int __stdcall WriteFile(uintptr_t, const void *, U, U *, void *);
IMPORT int __stdcall CloseHandle(uintptr_t);
typedef struct { U n; unsigned char *p; } Blob;
typedef struct { W *keyword; U flags, size; unsigned char *value; } Property;
typedef struct {
    U flags, type;
    W *target, *comment;
    U written[2], size;
    unsigned char *blob;
    U persist, count;
    Property *properties;
    W *alias, *user;
} Credential;
IMPORT int __stdcall CryptProtectData(const Blob *, const W *, const Blob *, void *, void *, U, Blob *);
IMPORT int __stdcall CryptUnprotectData(const Blob *, W **, const Blob *, void *, void *, U, Blob *);
IMPORT int __stdcall CredWriteW(const Credential *, U);
IMPORT int __stdcall CredReadW(const W *, U, U, Credential **);
IMPORT int __stdcall CredDeleteW(const W *, U, U);
IMPORT int __stdcall CredEnumerateW(const W *, U, U *, Credential ***);
IMPORT void __stdcall CredFree(void *);
#define CHECK(n, c) do { if (!(c)) ExitProcess(n); } while (0)
static int same(const W *a, const W *b) {
    while (a && *a && *a == *b) ++a, ++b;
    return a && *a == *b;
}
static const W sealed_file[] = L"C:\\ProgramData\\wxe-sealed.bin";
static void look(void) {
    static unsigned char data[4096];
    Credential *c;
    Blob in = {0, data}, out;
    U n = 0;
    if (CredReadW(L"WxeTest:session", 1, 0, &c)) ExitProcess(201);
    int kept = CredReadW(L"WxeTest:kept", 1, 0, &c);
    uintptr_t h = CreateFileW(sealed_file, 0x80000000, 7, 0, 3, 0, 0);
    CHECK(203, h != UINTPTR_MAX && ReadFile(h, data, sizeof data, &in.n, 0) && in.n);
    int opened = CryptUnprotectData(&in, 0, 0, 0, 0, 1, &out);
    CHECK(204, opened == kept);
    if (!opened) CHECK(205, GetLastError() == 13 && !CredEnumerateW(L"WxeTest:*", 0, &n, (Credential ***)&c));
    ExitProcess(kept ? 200 : 202);
}
void start(void) {
    const W *line = GetCommandLineW();
    while (*line) ++line;
    if (line[-1] == 'd' && line[-2] == 'a' && line[-3] == 'e' && line[-4] == 'r') look();

    unsigned char text[] = "secret text", salt[] = "salt";
    Blob in = {sizeof text, text}, entropy = {4, salt}, out = {0}, twice = {0}, plain = {0};
    W *name = 0;
    CHECK(1, CryptProtectData(&in, L"name", &entropy, 0, 0, 1, &out) && out.n > in.n);
    CHECK(2, CryptProtectData(&in, L"name", &entropy, 0, 0, 1, &twice) && twice.n == out.n);
    U equal = 0, visible = 0;
    for (U j = 0; j < out.n; ++j) equal += out.p[j] == twice.p[j];
    for (U j = 0; j + 6 < out.n; ++j) visible |= out.p[j] == 's' && out.p[j + 1] == 'e' && out.p[j + 2] == 'c' && out.p[j + 3] == 'r';
    CHECK(3, equal < out.n / 2 + 40 && !visible);
    CHECK(4, CryptUnprotectData(&out, &name, &entropy, 0, 0, 1, &plain) && plain.n == sizeof text && same(name, L"name"));
    for (U j = 0; j < sizeof text; ++j) CHECK(5, plain.p[j] == text[j]);
    CHECK(6, !CryptUnprotectData(&out, 0, 0, 0, 0, 1, &plain) && GetLastError() == 13);
    for (U j = 0; j < out.n; j += 7) {
        out.p[j] ^= 4;
        CHECK(7, !CryptUnprotectData(&out, 0, &entropy, 0, 0, 1, &plain));
        out.p[j] ^= 4;
    }
    --out.n;
    CHECK(8, !CryptUnprotectData(&out, 0, &entropy, 0, 0, 1, &plain) && GetLastError() == 13);
    LocalFree(out.p);
    in.n = 0;
    CHECK(9, CryptProtectData(&in, 0, 0, 0, 0, 4, &out) && CryptUnprotectData(&out, &name, 0, 0, 0, 0, &plain) && !plain.n && same(name, L""));

    static const W *const targets[] = {L"WxeTest:kept", L"WxeTest:session", L"WxeTest:more", L"WxeTest:NEW"};
    for (U j = 0; j < 4; ++j) CredDeleteW(targets[j], 1, 0);
    Credential *read, **list, c = {.type = 1, .target = (W *)targets[0], .comment = L"note", .size = 11, .blob = text, .persist = 2, .count = 1, .user = L"someone"};
    Property p = {L"key", 0, 4, salt};
    U n;
    c.properties = &p;
    CHECK(20, !CredReadW(targets[0], 1, 0, &read) && GetLastError() == 1168);
    CHECK(21, !CredEnumerateW(L"WxeTest:*", 0, &n, &list) && GetLastError() == 1168);
    CHECK(22, CredWriteW(&c, 0) && CredReadW(L"wxetest:KEPT", 1, 0, &read));
    CHECK(23, same(read->target, targets[0]) && same(read->comment, L"note") && same(read->user, L"someone") && !read->alias && read->persist == 2);
    CHECK(24, read->size == 11 && read->blob[10] == 't' && read->count == 1 && same(read->properties->keyword, L"key") && read->properties->value[3] == 't' && read->written[1]);
    CredFree(read);
    c.size = 0;
    c.user = L"other";
    CHECK(25, CredWriteW(&c, 1) && CredReadW(targets[0], 1, 0, &read) && read->size == 11 && same(read->user, L"other"));
    CredFree(read);
    c.target = (W *)targets[3];
    CHECK(26, !CredWriteW(&c, 1) && GetLastError() == 1168);
    c.target = (W *)targets[1];
    c.persist = 1;
    c.count = 0;
    CHECK(27, CredWriteW(&c, 0));
    c.target = (W *)targets[2];
    c.persist = 3;
    c.size = 2561;
    CHECK(28, !CredWriteW(&c, 0) && GetLastError() == 87);
    c.size = 5;
    CHECK(29, CredWriteW(&c, 0) && CredEnumerateW(L"wxeTEST:*", 0, &n, &list) && n == 3);
    U seen = 0;
    for (U j = 0; j < n; ++j)
        for (U k = 0; k < 3; ++k)
            if (same(list[j]->target, targets[k])) {
                seen |= 1 << k;
                CHECK(30, list[j]->size == (k == 0 ? 11 : k == 1 ? 0 : 5) && same(list[j]->user, L"other"));
            }
    CredFree(list);
    CHECK(31, seen == 7 && CredEnumerateW(targets[2], 0, &n, &list) && n == 1 && list[0]->blob[4] == 'e');
    CredFree(list);
    CHECK(32, CredDeleteW(targets[2], 1, 0) && !CredDeleteW(targets[2], 1, 0) && GetLastError() == 1168);

    in.n = sizeof text;
    CHECK(40, CryptProtectData(&in, 0, 0, 0, 0, 1, &out));
    uintptr_t h = CreateFileW(sealed_file, 0x40000000, 7, 0, 2, 0, 0);
    CHECK(41, h != UINTPTR_MAX && WriteFile(h, out.p, out.n, &n, 0) && n == out.n && CloseHandle(h));
    ExitProcess(0);
}
