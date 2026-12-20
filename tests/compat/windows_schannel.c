// SPDX-License-Identifier: MIT
// Freestanding Win64 SSPI probe. The default test does not use a network.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint8_t Byte;
typedef struct {
    uintptr_t id, tag;
} Handle;
typedef struct {
    U size, type;
    void *data;
} Buffer;
typedef struct {
    U version, count;
    Buffer *buffers;
} Buffers;
typedef struct {
    U version, format, certs;
    void *list, *store;
    U mappers;
    void *mapper;
    U lifetime, flags, count;
    void *settings;
} Credentials;
#define IMPORT __declspec(dllimport)
IMPORT void ExitProcess(U);
IMPORT U AcquireCredentialsHandleA(void *, const char *, U, void *, Credentials *, void *, void *, Handle *,
                                   void *);
IMPORT U InitializeSecurityContextA(Handle *, Handle *, const char *, U, U, U, Buffers *, U, Handle *,
                                    Buffers *, U *, void *);
IMPORT U DeleteSecurityContext(Handle *);
IMPORT U FreeCredentialsHandle(Handle *);
IMPORT U FreeContextBuffer(void *);
IMPORT U QuerySecurityPackageInfoW(const uint16_t *, void **);
IMPORT U EnumerateSecurityPackagesA(U *, void **);
IMPORT const uintptr_t *InitSecurityInterfaceA(void);
IMPORT U EncryptMessage(Handle *, U, Buffers *, U);
IMPORT U DecryptMessage(Handle *, Buffers *, U, U *);
IMPORT U QueryContextAttributesA(Handle *, U, void *);
#define CHECK(condition, code)                                                                               \
    do {                                                                                                     \
        if (!(condition))                                                                                    \
            ExitProcess(code);                                                                               \
    } while (0)
static Handle cred, ctx;
static Credentials c = {.version = 5, .flags = 0x30};
static Byte input[65536];
// A TLS 1.2 client offering HTTP/1.1 through ALPN.
static Byte http[] = {15, 0, 0, 0, 2, 0, 0, 0, 9, 0, 8, 'h', 't', 't', 'p', '/', '1', '.', '1'};
static Buffer protocols = {sizeof http, 18, http};
static Buffers initial = {0, 1, &protocols};
static Buffer in[] = {{0, 2, input}, {0, 0, NULL}}, out[] = {{0, 0, NULL}};
static Buffers src = {0, 2, in}, dst = {0, 1, out};
static U attrs;
#ifndef SERVER
#ifdef ONLINE
#error Set SERVER to the DNS name of a test server
#endif
#define SERVER "schannel.invalid"
#endif
static U step(int first) {
    return InitializeSecurityContextA(&cred, first ? NULL : &ctx, SERVER, 0x819c, 0, 0,
                                      first ? &initial : &src, 0, first ? &ctx : NULL, &dst, &attrs, NULL);
}
// Optional integration test. Build with -DONLINE -DSERVER='"host.example"'
// for an HTTPS HEAD request. DEST and PORT can direct the TCP connection
// to a local test fixture. EXPECT_ERROR requires a specific TLS failure.
#ifdef ONLINE
struct Address {
    int flags, family, type, protocol;
    uintptr_t len;
    char *canon;
    Byte *addr;
    struct Address *next;
};
IMPORT int getaddrinfo(const char *, const char *, const struct Address *, struct Address **);
IMPORT void freeaddrinfo(struct Address *);
IMPORT int WSAStartup(uint16_t, void *);
IMPORT int WSACleanup(void);
IMPORT uintptr_t socket(int, int, int);
IMPORT int connect(uintptr_t, void *, int);
IMPORT int closesocket(uintptr_t);
IMPORT int recv(uintptr_t, void *, int, int);
IMPORT int send(uintptr_t, const void *, int, int);
static Byte workspace[1024], ciphertext[20000];
static uintptr_t sock;
static void transmit(const Byte *b, U n) {
    while (n) {
        int sent = send(sock, b, n, 0);
        CHECK(sent > 0, 22);
        b += sent;
        n -= sent;
    }
}
#ifndef DEST
#define DEST SERVER
#endif
#ifndef PORT
#define PORT "443"
#endif
static void network(void) {
    CHECK(!WSAStartup(0x202, workspace), 19);
    struct Address hints = {.family = 2, .type = 1, .protocol = 6}, *a = NULL;
    CHECK(!getaddrinfo(DEST, PORT, &hints, &a) && a, 20);
    sock = socket(2, 1, 6);
    CHECK(!connect(sock, a->addr, a->len), 21);
    freeaddrinfo(a);
    U n = 0;
    for (U loop = 0;; ++loop) {
        CHECK(loop < 128, 23);
        if (out[0].size) {
            transmit(out[0].data, out[0].size);
            FreeContextBuffer(out[0].data);
        }
        int got = recv(sock, input + n, sizeof input - n, 0);
        CHECK(got > 0, 24);
        n += got;
        in[0] = (Buffer){n, 2, input};
        in[1] = (Buffer){0};
        U result = step(0);
        if (result == 0x80090318u)
            continue;
#ifdef EXPECT_ERROR
        if (result == EXPECT_ERROR) {
            closesocket(sock);
            WSACleanup();
            return;
        }
        CHECK(result != 0, 25);
#endif
        CHECK(!result || result == 0x90312u, result);
        if (!result)
            break;
        n = in[1].type == 5 ? in[1].size : 0;
        for (U i = 0; i < n; ++i)
            input[i] = ((Byte *)in[1].data)[i];
    }
    Byte protocol[264];
    CHECK(!QueryContextAttributesA(&ctx, 35, protocol), 31);
    if (protocol[0]) {
        CHECK(protocol[0] == 1 && protocol[4] == 2 && protocol[8] == 8, 32);
        for (U i = 0; i < 8; ++i)
            CHECK(protocol[9 + i] == "http/1.1"[i], 33);
    }
    U sizes[5];
    CHECK(!QueryContextAttributesA(&ctx, 4, sizes) && sizes[0] <= 13 && sizes[1] == 16, 26);
    static const char head[] = "HEAD / HTTP/1.1\r\nHost: " SERVER "\r\nConnection: close\r\n\r\n";
    for (U i = 0; i < sizeof head - 1; ++i)
        ciphertext[sizes[0] + i] = head[i];
    Buffer args[] = {{sizes[0], 7, ciphertext},
                     {sizeof head - 1, 1, ciphertext + sizes[0]},
                     {sizes[1], 6, ciphertext + sizes[0] + sizeof head - 1},
                     {0}};
    Buffers msg = {0, 4, args};
    CHECK(!EncryptMessage(&ctx, 0, &msg, 0), 27);
    transmit(ciphertext, args[0].size + args[1].size + args[2].size);
    n = 0;
    for (;;) {
        int got = recv(sock, input + n, sizeof input - n, 0);
        CHECK(got > 0, 28);
        n += got;
        args[0] = (Buffer){n, 1, input};
        args[1] = args[2] = args[3] = (Buffer){0};
        U result = DecryptMessage(&ctx, &msg, 0, NULL);
        if (result == 0x80090318u)
            continue;
        CHECK(!result && args[1].type == 1 && args[1].size >= 5, 29);
        for (U i = 0; i < 5; ++i)
            CHECK(((Byte *)args[1].data)[i] == "HTTP/"[i], 30);
        break;
    }
    closesocket(sock);
    WSACleanup();
}
#endif

void mainCRTStartup(void) {
    U count;
    void *info;
    const uintptr_t *table = InitSecurityInterfaceA();
    CHECK(table && table[0] == 1 && table[3] && table[6] && table[25] && table[26], 1);
    CHECK(EnumerateSecurityPackagesA(&count, &info) == 0 && count && info, 2);
    CHECK(FreeContextBuffer(info) == 0 && FreeContextBuffer(info) != 0, 3);
    CHECK(QuerySecurityPackageInfoW(L"Schannel", &info) == 0 && info && FreeContextBuffer(info) == 0, 4);
    CHECK(QuerySecurityPackageInfoW(L"missing", &info) != 0, 5);
    c.flags |= 4; // Disabling server-name checks is unsupported.
    CHECK(AcquireCredentialsHandleA(NULL, "Schannel", 2, NULL, &c, NULL, NULL, &cred, NULL) != 0, 6);
    c.flags &= ~4u;
    CHECK(AcquireCredentialsHandleA(NULL, "Schannel", 2, NULL, &c, NULL, NULL, &cred, NULL) == 0, 7);
    U status = step(1);
    CHECK(status == 0x90312u && (attrs & 0x819c) == 0x819c && out[0].size > 40, 8);
    Byte *hello = out[0].data;
    CHECK(out[0].type == 2 && hello && hello[0] == 22 && hello[5] == 1, 9);
    CHECK(EncryptMessage(&ctx, 0, NULL, 0) != 0 && DecryptMessage(&ctx, NULL, 0, NULL) != 0, 10);
#ifdef ONLINE
    network();
#else
    CHECK(FreeContextBuffer(hello) == 0, 11);
    input[0] = 21;
    input[1] = 3;
    input[2] = 3;
    input[3] = 0;
    input[4] = 2;
    input[5] = 2;
    input[6] = 40;
    in[0].size = 6;
    CHECK(step(0) == 0x80090318u, 12);
    in[0].size = 7;
    CHECK(step(0) == 0x80090326u, 13);
#endif
    CHECK(DeleteSecurityContext(&ctx) == 0 && DeleteSecurityContext(&ctx) != 0, 14);
    CHECK(FreeCredentialsHandle(&cred) == 0 && FreeCredentialsHandle(&cred) != 0, 15);
    ExitProcess(0);
}
