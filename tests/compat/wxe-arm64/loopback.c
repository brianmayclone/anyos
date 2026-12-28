// SPDX-License-Identifier: MIT
// On the disposable guest disk only. Serve one HTTP request to a real
// Windows ARM64 curl process, then check its output including binary bytes.
#include <stdint.h>
#include <stddef.h>

typedef void *H;
typedef uint32_t U32;
typedef uint16_t W;
typedef uintptr_t Socket;
typedef struct { W family, port; U32 ip; unsigned char padding[8]; } Address;
typedef struct {
    U32 size;
    void *reserved, *desktop, *title;
    U32 x, y, width, height, columns, rows, fill, flags;
    W show, reserved_size;
    void *reserved_bytes;
    H in, out, err;
} Startup;
typedef struct { H process, thread; U32 pid, tid; } Child;
_Static_assert(sizeof(Address) == 16 && sizeof(Startup) == 104 &&
               sizeof(Child) == 24, "Win64 ABI");

#define API __declspec(dllimport)
API int WSAStartup(W, void *);
API int WSACleanup(void);
API Socket socket(int, int, int);
API int bind(Socket, const Address *, int);
API int listen(Socket, int);
API Socket accept(Socket, Address *, int *);
API int recv(Socket, void *, int, int);
API int send(Socket, const void *, int, int);
API int closesocket(Socket);
API H CreateThread(void *, size_t, U32 (*)(void *), void *, U32, U32 *);
API int CreateProcessW(const W *, W *, void *, void *, int, U32, void *, const W *, Startup *, Child *);
API U32 WaitForSingleObject(H, U32);
API int GetExitCodeProcess(H, U32 *);
API int GetExitCodeThread(H, U32 *);
API int TerminateProcess(H, U32);
API int CloseHandle(H);
API H CreateFileW(const W *, U32, U32, void *, U32, U32, H);
API int ReadFile(H, void *, U32, U32 *, void *);
API int DeleteFileW(const W *);
API __declspec(noreturn) void ExitProcess(U32);

#define BODY "anyOS\0WXE\r\n\x1a\xff" "test"
static const char payload[] = BODY;
static const char response[] = "HTTP/1.1 200 OK\r\nContent-Length: 17\r\n"
                               "Connection: close\r\nContent-Type: application/octet-stream\r\n\r\n" BODY;
_Static_assert(sizeof(payload) - 1 == 17, "Content-Length");
static const W path[] = L"C:\\test\\result.bin";

static U32 exchange(Socket peer) {
    static const char request[] = "GET /arm64 HTTP/1.1\r\n";
    char buf[2048];
    int used = 0;
    for (;;) {
        if (used == sizeof(buf)) return 61;
        int n = recv(peer, buf + used, sizeof(buf) - used, 0);
        if (n <= 0) return 62;
        used += n;
        if (used >= 4 && buf[used-4] == '\r' && buf[used-3] == '\n' &&
            buf[used-2] == '\r' && buf[used-1] == '\n') break;
    }
    if (used < (int)sizeof(request) - 1) return 63;
    for (size_t i = 0; i < sizeof(request) - 1; ++i)
        if (buf[i] != request[i]) return 64;

    for (size_t sent = 0; sent < sizeof(response) - 1;) {
        int n = send(peer, response + sent, sizeof(response) - 1 - sent, 0);
        if (n <= 0) return 65;
        sent += n;
    }
    return 0;
}

static U32 serve(void *arg) {
    Socket peer = accept((Socket)arg, NULL, NULL);
    if (peer == UINTPTR_MAX) return 60;
    U32 result = exchange(peer);
    if (closesocket(peer)) return 66;
    return result;
}

static U32 verify(void) {
    H file = CreateFileW(path, 0x80000000, 0, NULL, 3, 0x80, NULL);
    if (file == (H)-1) return 71;
    char data[sizeof(payload)]; // One more than the expected byte count.
    U32 n = 0;
    int ok = ReadFile(file, data, sizeof(data), &n, NULL);
    if (!CloseHandle(file)) return 72;
    if (!ok || n != sizeof(payload) - 1) return 73;
    for (U32 i = 0; i < n; ++i)
        if (data[i] != payload[i]) return 74;
    return 42;
}

void mainCRTStartup(void) {
    // Refuse to overwrite an existing file. curl may truncate the empty
    // file we create, so a no-op client cannot pass the comparison.
    H file = CreateFileW(path, 0x40000000, 0, NULL, 1, 0x80, NULL);
    if (file == (H)-1 || !CloseHandle(file)) ExitProcess(50);
    uint64_t data[52];
    if (WSAStartup(0x202, data)) ExitProcess(51);
    Socket server = socket(2, 1, 0);
    if (server == UINTPTR_MAX) ExitProcess(52);
    // 18080 = 0x46a0. sockaddr_in uses network byte order.
    Address loopback = {2, 0xa046, 0x0100007f, {0}};
    if (bind(server, &loopback, sizeof(loopback)) || listen(server, 1)) ExitProcess(53);
    H worker = CreateThread(NULL, 0, serve, (void *)server, 0, NULL);
    if (!worker) ExitProcess(54);

    // -q must be first to disable curlrc. No proxy, hostname or redirects.
    static W command[] = L"curl.exe -q --noproxy * --http1.1 --max-time 20 -fsS "
                         L"-o result.bin http://127.0.0.1:18080/arm64";
    static Startup si = {.size = sizeof(si)};
    Child c;
    if (!CreateProcessW(L"C:\\test\\curl.exe", command, NULL, NULL, 0, 0, NULL,
                        L"C:\\test", &si, &c)) ExitProcess(55);
    if (WaitForSingleObject(c.process, 30000)) {
        TerminateProcess(c.process, 80);
        ExitProcess(56);
    }
    U32 code;
    if (!GetExitCodeProcess(c.process, &code) || !CloseHandle(c.process) ||
        !CloseHandle(c.thread)) ExitProcess(57);
    if (code) ExitProcess(code < 100 ? 100 + code : 58);
    if (WaitForSingleObject(worker, 3000) || !GetExitCodeThread(worker, &code) ||
        !CloseHandle(worker)) ExitProcess(59);
    if (code) ExitProcess(code);
    if (closesocket(server) || WSACleanup()) ExitProcess(67);
    U32 result = verify();
    if (!DeleteFileW(path)) ExitProcess(75);
    ExitProcess(result);
}
