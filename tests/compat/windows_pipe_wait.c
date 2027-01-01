// SPDX-License-Identifier: MIT
// Named pipes as installers and .NET use them: a server that polls for its
// client (PIPE_NOWAIT), overlapped requests with an event, messages longer
// than the buffer, peeking, cancelling, a completion port and writes that are
// longer than what a pipe holds.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define I __declspec(dllimport)
#define API __stdcall
typedef struct { uintptr_t status, bytes; U offset, high; H event; } Overlapped;
I __declspec(noreturn) void API ExitProcess(U);
I U API GetLastError(void);
I void *API VirtualAlloc(void *, H, U, U);
I int API VirtualProtect(void *, H, U, U *);
I int API VirtualFree(void *, H, U);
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
I U API WaitForMultipleObjects(U, const H *, int, U);
I int API SetEvent(H);
I int API GetOverlappedResult(H, Overlapped *, U *, int);
I int API CancelIoEx(H, Overlapped *);
I H API CreateIoCompletionPort(H, H, uintptr_t, U);
I int API GetQueuedCompletionStatus(H, U *, uintptr_t *, Overlapped **, U);
I H API CreateThread(void *, uintptr_t, U(API *)(void *), void *, U, U *);
I int API GetExitCodeThread(H, U *);
I void API Sleep(U);
I U API SleepEx(U, int);
I void API SetLastError(U);
I int API CancelIo(H);
typedef void(API *Routine)(U, U, Overlapped *);
I int API ReadFileEx(H, void *, U, Overlapped *, Routine);
I int API WriteFileEx(H, const void *, U, Overlapped *, Routine);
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

static U ran, last_error, last_bytes;
static Overlapped *last_record;
static void API note(U error, U bytes, Overlapped *ov) {
    ++ran;
    last_error = error;
    last_bytes = bytes;
    last_record = ov;
}

enum { LONG = 3000001 };
static unsigned char sent[LONG], got[LONG];
static int same(void) {
    for (U i = 0; i < LONG; i++)
        if (got[i] != sent[i]) return 0;
    return 1;
}
// Takes LONG bytes in parts, after a moment in which the pipe fills up.
static U API drain(void *arg) {
    U all = 0, n = 0;
    Sleep(100);
    while (all < LONG && ReadFile((H)arg, got + all, 70000, &n, 0) && n) all += n;
    return all;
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
    // Only the bytes that are actually copied must be writable. A failed
    // copy across a protected page must leave the entire message queued.
    char *pages = VirtualAlloc(0, 8192, 0x3000, 4);
    U previous;
    CHECK(110, pages && VirtualProtect(pages + 4096, 4096, 1, &previous));
    char *edge = pages + 4095;
    CHECK(111, WriteFile(client, "xy", 2, &n, 0) && n == 2);
    CHECK(112, !PeekNamedPipe(server, edge, 2, &n, &all, &left) && GetLastError() == 998);
    CHECK(113, !ReadFile(server, edge, 2, &n, 0) && GetLastError() == 998);
    CHECK(114, ReadFile(server, text, 1, &n, 0) && n == 1 && text[0] == 'x');
    CHECK(115, PeekNamedPipe(server, edge, 2, &n, &all, &left) && n == 1 && all == 1 && *edge == 'y');
    *edge = 0;
    CHECK(116, ReadFile(server, edge, 2, &n, 0) && n == 1 && *edge == 'y');
    // A bad write must not enqueue even the valid prefix. With just one
    // byte of space, a nonblocking writer must not touch the second byte.
    CHECK(118, !WriteFile(client, edge, 2, &n, 0) && GetLastError() == 998 && n == 0);
    CHECK(119, PeekNamedPipe(server, 0, 0, 0, &all, 0) && !all);
    mode = 1;
    CHECK(120, SetNamedPipeHandleState(client, &mode, 0, 0));
    enum { ROOM = 256 * 1024 };
    CHECK(121, WriteFile(client, sent, ROOM - 1, &n, 0) && n == ROOM - 1);
    CHECK(122, WriteFile(client, edge, 2, &n, 0) && n == 1);
    CHECK(123, WriteFile(client, edge + 1, 1, &n, 0) && !n);
    CHECK(124, ReadFile(server, got, ROOM, &n, 0) && n == ROOM && got[ROOM - 1] == 'y');
    CHECK(117, VirtualFree(pages, 0, 0x8000));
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

    // Without an event the pipe handle itself is signaled at the end of an
    // operation, alone and among several objects.
    server = CreateNamedPipeW(PIPE, DUPLEX | OVERLAPPED_FLAG, MESSAGES, 1, 4096, 4096, 0, 0);
    CHECK(42, server != NONE && !ConnectNamedPipe(server, &ov) && GetLastError() == 997);
    CHECK(43, WaitForSingleObject(server, 50) == 258);
    client = CreateFileW(PIPE, GENERIC, 0, 0, 3, 0, 0);
    CHECK(44, client != NONE && !WaitForSingleObject(server, 5000) && GetOverlappedResult(server, &ov, &n, 0));
    H both[2] = {CreateEventW(0, 1, 0, 0), server};
    CHECK(45, !ReadFile(server, text, 8, 0, &ov) && GetLastError() == 997);
    CHECK(46, WaitForMultipleObjects(2, both, 0, 50) == 258);
    CHECK(47, WriteFile(client, "handle", 6, &n, 0) && WaitForMultipleObjects(2, both, 0, 5000) == 1);
    CHECK(48, WaitForMultipleObjects(2, both, 1, 20) == 258 && SetEvent(both[0]) && !WaitForMultipleObjects(2, both, 1, 5000));
    CHECK(49, GetOverlappedResult(server, &ov, &n, 0) && n == 6 && text[5] == 'e');
    CloseHandle(both[0]);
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
    CloseHandle(client);
    CloseHandle(server);

    // Long writes: a byte pipe that waits, then one with overlapped writes
    for (U i = 0; i < LONG; i++) sent[i] = (unsigned char)(i * 7 + i / 251);
    U code = 0;
    server = CreateNamedPipeW(PIPE, DUPLEX, 0, 1, 4096, 4096, 0, 0);
    client = CreateFileW(PIPE, GENERIC, 0, 0, 3, 0, 0);
    CHECK(60, server != NONE && client != NONE);
    thread = CreateThread(0, 0, drain, (void *)client, 0, 0);
    CHECK(61, WriteFile(server, sent, LONG, &n, 0) && n == LONG);
    CHECK(62, !WaitForSingleObject(thread, 20000) && GetExitCodeThread(thread, &code) && code == LONG && same());
    CloseHandle(client);
    CloseHandle(server);
    server = CreateNamedPipeW(PIPE, DUPLEX | OVERLAPPED_FLAG, 0, 1, 4096, 4096, 0, 0);
    client = CreateFileW(PIPE, GENERIC, 0, 0, 3, 0, 0);
    CHECK(63, server != NONE && client != NONE);
    Overlapped first = {0}, second = {0}, mine = {0};
    first.event = CreateEventW(0, 1, 0, 0);
    second.event = CreateEventW(0, 1, 0, 0);
    CHECK(64, !WriteFile(server, sent, LONG - 5, 0, &first) && GetLastError() == 997);
    CHECK(65, !WriteFile(server, sent + LONG - 5, 5, 0, &second) && GetLastError() == 997);
    CHECK(66, WaitForSingleObject(first.event, 50) == 258);
    for (U i = 0; i < LONG; i++) got[i] = 0;
    thread = CreateThread(0, 0, drain, (void *)client, 0, 0);
    CHECK(67, GetOverlappedResult(server, &first, &n, 1) && n == LONG - 5);
    CHECK(68, GetOverlappedResult(server, &second, &n, 1) && n == 5);
    CHECK(69, !WaitForSingleObject(thread, 20000) && GetExitCodeThread(thread, &code) && code == LONG && same());
    // Cancelling a write that waits
    CHECK(70, !WriteFile(server, sent, LONG, 0, &first) && GetLastError() == 997);
    CHECK(71, CancelIoEx(server, &first));
    CHECK(72, !GetOverlappedResult(server, &first, &n, 1) && GetLastError() == 995);
    CloseHandle(client);
    CloseHandle(server);

    // One long message arrives whole
    server = CreateNamedPipeW(PIPE, DUPLEX, MESSAGES, 1, 4096, 4096, 0, 0);
    client = CreateFileW(PIPE, GENERIC, 0, 0, 3, 0, 0);
    CHECK(73, server != NONE && client != NONE);
    CHECK(74, WriteFile(server, sent, LONG, &n, 0) && n == LONG);
    for (U i = 0; i < LONG; i++) got[i] = 0;
    CHECK(75, ReadFile(client, got, LONG, &n, 0) && n == LONG && same());
    CloseHandle(client);
    CloseHandle(server);

    // What one write brought is there in one piece, though it is more than the
    // buffer, and also behind data that still waits.
    server = CreateNamedPipeW(PIPE, DUPLEX | OVERLAPPED_FLAG, 0, 1, 4096, 4096, 0, 0);
    client = CreateFileW(PIPE, GENERIC, 0, 0, 3, OVERLAPPED_FLAG, 0);
    CHECK(76, server != NONE && client != NONE);
    for (U i = 0; i < 5; i++) {
        enum { PART = 200000, WHOLE = 1048576 };
        for (U k = 0; k < LONG; k++) got[k] = 0;
        CHECK(77, WriteFile(server, sent, PART, 0, &first) || GetLastError() == 997);
        CHECK(78, WriteFile(server, sent + PART, WHOLE, 0, &second) || GetLastError() == 997);
        CHECK(79, ReadFile(client, got, PART, 0, &mine) || GetLastError() == 997);
        CHECK(100, GetOverlappedResult(client, &mine, &n, 1) && n == PART);
        CHECK(101, ReadFile(client, got + PART, WHOLE, 0, &mine) || GetLastError() == 997);
        CHECK(102, GetOverlappedResult(client, &mine, &n, 1) && n == WHOLE);
        CHECK(103, GetOverlappedResult(server, &first, &n, 1) && n == PART);
        CHECK(104, GetOverlappedResult(server, &second, &n, 1) && n == WHOLE);
        for (U k = 0; k < PART + WHOLE; k++) CHECK(105, got[k] == sent[k]);
    }
    CloseHandle(client);
    CloseHandle(server);

    // Completion routines: a started transfer succeeds and keeps the last
    // error, its routine runs once the thread waits for one. The event member
    // is the application's own.
    server = CreateNamedPipeW(PIPE, DUPLEX | OVERLAPPED_FLAG, MESSAGES, 1, 4096, 4096, 0, 0);
    client = CreateFileW(PIPE, GENERIC, 0, 0, 3, 0, 0);
    CHECK(80, server != NONE && client != NONE);
    mine.event = 0x1234;
    char part[8] = {0};
    SetLastError(77);
    CHECK(81, ReadFileEx(server, part, 4, &mine, note) && GetLastError() == 77 && !ran);
    CHECK(82, !SleepEx(20, 1) && !ran);
    CHECK(83, WriteFile(client, "abcdef", 6, &n, 0) && n == 6);
    Sleep(50);
    CHECK(84, !ran && SleepEx(5000, 1) == 0xc0 && ran == 1 && last_error == 234 && last_bytes == 4 && last_record == &mine);
    CHECK(85, part[0] == 'a' && part[3] == 'd' && mine.event == 0x1234);
    // What is already there still reports through the routine.
    CHECK(86, ReadFileEx(server, part, 8, &mine, note) && ran == 1 && SleepEx(5000, 1) == 0xc0);
    CHECK(87, ran == 2 && !last_error && last_bytes == 2 && part[0] == 'e');
    CHECK(88, WriteFileEx(server, "xy", 2, &mine, note) && SleepEx(5000, 1) == 0xc0 && ran == 3 && !last_error && last_bytes == 2);
    CHECK(89, ReadFile(client, part, 8, &n, 0) && n == 2 && part[1] == 'y');
    CHECK(90, ReadFileEx(server, part, 8, &mine, note) && CancelIo(server) && SleepEx(5000, 1) == 0xc0 && ran == 4 && last_error == 995);
    CHECK(91, ReadFileEx(server, part, 8, &mine, note) && CloseHandle(client) && SleepEx(5000, 1) == 0xc0 && ran == 5 && last_error == 109);
    CHECK(92, !ReadFileEx(server, part, 8, &mine, note) && GetLastError() == 109 && ran == 5);
    ExitProcess(0);
}
