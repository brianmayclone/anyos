// SPDX-License-Identifier: MIT
// Vectored continue handlers run after a handler lets the program go on, and
// not for an exception that nobody takes. Also GetQueuedCompletionStatusEx.
// Exit code 0, or the number of the line that failed.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
typedef struct { struct { U code; } *record; void *context; } Pointers;
typedef int(__stdcall *Handler)(Pointers *);
API(void) ExitProcess(U);
API(U) GetLastError(void);
API(void *) AddVectoredExceptionHandler(U, Handler);
API(U) RemoveVectoredExceptionHandler(void *);
API(void *) AddVectoredContinueHandler(U, Handler);
API(U) RemoveVectoredContinueHandler(void *);
API(void) RaiseException(U, U, U, const uintptr_t *);
API(H) CreateIoCompletionPort(H, H, uintptr_t, U);
API(int) PostQueuedCompletionStatus(H, U, uintptr_t, void *);
API(int) GetQueuedCompletionStatusEx(H, void *, U, U *, U, int);
#define CHECK(ok) do { if (!(ok)) ExitProcess(__LINE__); } while (0)

static U order[8], count;
static int verdict = -1;
static int __stdcall takes(Pointers *p) { order[count++] = p->record->code == 0xe0001234 ? 1 : 9; return -1; }
static int __stdcall first(Pointers *p) { order[count++] = p->record->code == 0xe0001234 ? 2 : 9; return verdict; }
static int __stdcall last(Pointers *p) { order[count++] = p->record->code == 0xe0001234 ? 3 : 9; return 0; }

void __stdcall start(void) {
    void *vector = AddVectoredExceptionHandler(1, takes);
    void *b = AddVectoredContinueHandler(0, last), *a = AddVectoredContinueHandler(1, first);
    CHECK(vector && a && b && a != b && !AddVectoredContinueHandler(0, NULL));
    RaiseException(0xe0001234, 0, 0, NULL);
    CHECK(count == 2 && order[0] == 1 && order[1] == 2); // the first one ends the search
    verdict = 0;
    RaiseException(0xe0001234, 0, 0, NULL);
    CHECK(count == 5 && order[2] == 1 && order[3] == 2 && order[4] == 3);
    CHECK(!RemoveVectoredExceptionHandler(a) && !RemoveVectoredContinueHandler(vector)); // two lists
    CHECK(RemoveVectoredContinueHandler(a) && !RemoveVectoredContinueHandler(a) && RemoveVectoredContinueHandler(b));
    RaiseException(0xe0001234, 0, 0, NULL);
    CHECK(count == 6 && RemoveVectoredExceptionHandler(vector));

    struct { uintptr_t key; void *overlapped; uintptr_t internal; U bytes; } entries[4];
    CHECK(sizeof entries[0] == 4 * sizeof(void *));
    U n = 9;
    const H port = CreateIoCompletionPort((H)-1, 0, 0, 0);
    CHECK(port && !GetQueuedCompletionStatusEx(port, entries, 4, &n, 0, 0) && GetLastError() == 258 && !n);
    for (U i = 0; i < 5; ++i) CHECK(PostQueuedCompletionStatus(port, 10 + i, 20 + i, (void *)(uintptr_t)(30 + i)));
    CHECK(GetQueuedCompletionStatusEx(port, entries, 4, &n, 1000, 0) && n == 4);
    for (U i = 0; i < 4; ++i)
        CHECK(entries[i].bytes == 10 + i && entries[i].key == 20 + i && entries[i].overlapped == (void *)(uintptr_t)(30 + i));
    CHECK(GetQueuedCompletionStatusEx(port, entries, 4, &n, 1000, 0) && n == 1 && entries[0].key == 24);
    ExitProcess(0);
}
