// SPDX-License-Identifier: MIT
// Named pipes as installers and .NET use them: a server that polls for its
// client (PIPE_NOWAIT), overlapped requests with an event, messages longer
// than the buffer, peeking, cancelling and a completion port.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define I __declspec(dllimport)
#define API __stdcall
typedef struct { uintptr_t status, bytes; U offset, high; H event; } Overlapped;
I __declspec(noreturn) void API ExitProcess(U);
I U API GetLastError(void);
I H API CreateNamedPipeW(const W *, U, U, U, U, U, U, void *);
I int API ConnectNamedPipe(H, Overlapped *);
I int API DisconnectNamedPipe(H);
I int API SetNamedPipeHandleState(H, const U *, const U *, const U *);
I int API GetNamedPipeHandleStateW(H, U *, U *, U *, U *, W *, U);
I int API PeekNamedPipe(H, void *, U, U *, U *, U *);
I int API WaitNamedPipeW(const W *, U);
I int API TransactNamedPipe(H, const void *, U, void *, U, U *, Overlapped *);
I H API CreateFileW(const W *, U, U, void *, U, U, H);
I int API ReadFile(H, void *, U, U *, Overlapped *);
I int API WriteFile(H, const void *, U, U *, Overlapped *);
I int API CloseHandle(H);
I H API CreateEventW(void *, int, int, const W *);
I U API WaitForSingleObject(H, U);
I int API GetOverlappedResult(H, Overlapped *, U *, int);
I int API CancelIoEx(H, Overlapped *);
I H API CreateIoCompletionPort(H, H, uintptr_t, U);
I int API GetQueuedCompletionStatus(H, U *, uintptr_t *, Overlapped **, U);
I H API CreateThread(void *, uintptr_t, U(API *)(void *), void *, U, U *);
I void API Sleep(U);
#define CHECK(code, ok) do { if (!(ok)) ExitProcess(code); } while (0)
#define PIPE L"\\\\.\\pipe\\anyos-wait"
#define NONE ((H)-1)
enum { DUPLEX = 3, OVERLAPPED_FLAG = 0x40000000, MESSAGES = 6, GENERIC = (int)0xc0000000 };

static U API answer(void *arg) {
    char text[8];
    U n = 0;
    if (!ReadFile((H)arg, text, 8, &n, 0) || n != 4) return 1;
    return !WriteFile((H)arg, "reply!", 6, &n, 0) || n != 6;
}

void entry(void) {
    char text[16];
    U n = 0, left = 0, all = 0, state = 0;
    // A server that polls
    H server = CreateNamedPipeW(PIPE, DUPLEX | 0x80000, 0, 1, 4096, 4096, 1, 0);
    CHECK(1, server != NONE);
    U mode = 1; // PIPE_READMODE_BYTE | PIPE_NOWAIT
    CHECK(2, SetNamedPipeHandleState(server, &mode, 0, 0));
    CHECK(3, GetNamedPipeHandleStateW(server, &state, 0, 0, 0, 0, 0) && state == 1);
    CHECK(4, !ConnectNamedPipe(server, 0) && GetLastError() == 536);
    CHECK(5, WaitNamedPipeW(PIPE, 100));
    H client = CreateFileW(PIPE, GENERIC, 0, 0, 3, 0, 0);
    CHECK(6, client != NONE);
    CHECK(7, !ConnectNamedPipe(server, 0) && GetLastError() == 535);
    CHECK(8, !ReadFile(server, text, 4, &n, 0) && GetLastError() == 232);
    mode = 0;
    CHECK(9, SetNamedPipeHandleState(server, &mode, 0, 0));
    CHECK(10, WriteFile(client, "abcdef", 6, &n, 0) && n == 6);
    CHECK(11, PeekNamedPipe(server, text, 2, &n, &all, &left) && n == 2 && all == 6 && text[1] == 'b');
    CHECK(12, ReadFile(server, text, 4, &n, 0) && n == 4 && text[3] == 'd');
    CHECK(13, ReadFile(server, text, 4, &n, 0) && n == 2 && text[1] == 'f');
    CHECK(14, CloseHandle(client));
    CHECK(15, !ReadFile(server, text, 4, &n, 0) && GetLastError() == 109);
    CHECK(16, CloseHandle(server));

    // Overlapped messages with an event
    H event = CreateEventW(0, 1, 0, 0);
    Overlapped ov = {0};
    ov.event = event;
    server = CreateNamedPipeW(PIPE, DUPLEX | OVERLAPPED_FLAG, MESSAGES, 1, 4096, 4096, 0, 0);
    CHECK(20, server != NONE);
    CHECK(21, !ConnectNamedPipe(server, &ov) && GetLastError() == 997);
    CHECK(22, !GetOverlappedResult(server, &ov, &n, 0) && GetLastError() == 996);
    client = CreateFileW(PIPE, GENERIC, 0, 0, 3, 0, 0);
    CHECK(23, client != NONE && !WaitForSingleObject(event, 5000));
    CHECK(24, GetOverlappedResult(server, &ov, &n, 0));
    CHECK(25, !ReadFile(server, text, 4, &n, &ov) && GetLastError() == 997);
    CHECK(26, WaitForSingleObject(event, 0) == 258);
    CHECK(27, WriteFile(client, "message", 7, &n, 0) && n == 7);
    CHECK(28, !GetOverlappedResult(server, &ov, &n, 1) && GetLastError() == 234 && n == 4 && text[3] == 's');
    CHECK(29, ReadFile(server, text, 8, &n, &ov) || GetLastError() == 997);
    CHECK(30, GetOverlappedResult(server, &ov, &n, 1) && n == 3 && text[2] == 'e');
    // Cancelling a read that waits, with nobody listening to the event
    ov.event = 0;
    CHECK(31, !ReadFile(server, text, 4, &n, &ov) && GetLastError() == 997);
    CHECK(32, CancelIoEx(server, &ov));
    CHECK(33, !GetOverlappedResult(server, &ov, &n, 1) && GetLastError() == 995);
    CHECK(34, !CancelIoEx(server, &ov) && GetLastError() == 1168);
    // The same through a completion port
    H port = CreateIoCompletionPort(server, 0, 77, 0);
    CHECK(35, port != 0);
    CHECK(36, !ReadFile(server, text, 4, 0, &ov) && GetLastError() == 997);
    CHECK(37, WriteFile(client, "port", 4, &n, 0));
    Overlapped *done = 0;
    uintptr_t key = 0;
    CHECK(38, GetQueuedCompletionStatus(port, &n, &key, &done, 5000) && done == &ov && key == 77 && n == 4 && text[0] == 'p');
    CHECK(39, WriteFile(server, "back", 4, 0, &ov));
    CHECK(40, GetQueuedCompletionStatus(port, &n, &key, &done, 5000) && done == &ov && n == 4);
    CHECK(41, ReadFile(client, text, 16, &n, 0) && n == 4 && text[3] == 'k');
    CloseHandle(port);
    CloseHandle(client);
    CloseHandle(server);

    // One request and its reply, first with too little room
    server = CreateNamedPipeW(PIPE, DUPLEX, MESSAGES, 1, 4096, 4096, 0, 0);
    client = CreateFileW(PIPE, GENERIC, 0, 0, 3, 0, 0);
    CHECK(50, server != NONE && client != NONE);
    mode = 2;
    CHECK(51, SetNamedPipeHandleState(client, &mode, 0, 0));
    H thread = CreateThread(0, 0, answer, (void *)server, 0, 0);
    CHECK(52, !TransactNamedPipe(client, "ask?", 4, text, 4, &n, 0) && GetLastError() == 234 && n == 4 && text[0] == 'r');
    CHECK(53, ReadFile(client, text, 8, &n, 0) && n == 2 && text[1] == '!');
    CHECK(54, !WaitForSingleObject(thread, 5000));
    CHECK(55, DisconnectNamedPipe(server) && !ReadFile(client, text, 4, &n, 0));
    ExitProcess(0);
}
