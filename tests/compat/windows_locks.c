// SPDX-License-Identifier: MIT
// Locks and waits of PE32 and PE32+ with several threads at once. Exit code 0
// or the number of the first failed check. "late" counts waits that took far
// longer than a wake: a lost wake shows up there and nowhere else.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define CALL __stdcall
#define CHECK(n, e) do { if (!(e)) ExitProcess(n); } while (0)
API void CALL ExitProcess(U);
API U CALL GetCurrentThreadId(void);
API H CALL GetStdHandle(U);
API int CALL WriteFile(H, const void *, U, U *, void *);
API int CALL CloseHandle(H);
API H CALL CreateThread(void *, uintptr_t, U(CALL *)(void *), void *, U, U *);
API H CALL CreateEventA(void *, int, int, const char *);
API H CALL CreateMutexA(void *, int, const char *);
API H CALL CreateSemaphoreA(void *, int, int, const char *);
API int CALL SetEvent(H);
API int CALL ResetEvent(H);
API int CALL ReleaseMutex(H);
API int CALL ReleaseSemaphore(H, int, int *);
API U CALL WaitForSingleObject(H, U);
API U CALL WaitForMultipleObjects(U, const H *, int, U);
API void CALL Sleep(U);
API int CALL QueryPerformanceCounter(int64_t *);
API int CALL QueryPerformanceFrequency(int64_t *);
API void CALL InitializeCriticalSection(void *);
API void CALL EnterCriticalSection(void *);
API int CALL TryEnterCriticalSection(void *);
API void CALL LeaveCriticalSection(void *);
API void CALL DeleteCriticalSection(void *);
API void CALL AcquireSRWLockExclusive(void *);
API void CALL AcquireSRWLockShared(void *);
API void CALL ReleaseSRWLockExclusive(void *);
API void CALL ReleaseSRWLockShared(void *);
API int CALL SleepConditionVariableCS(void *, void *, U);
API int CALL SleepConditionVariableSRW(void *, void *, U, U);
API void CALL WakeConditionVariable(void *);
API void CALL WakeAllConditionVariable(void *);

int _fltused; // the compiler refers to it for floating point
enum { THREADS = 6, FOREVER = 20000, TIMEOUT = 258 };
static uintptr_t section[8], srw, filled, emptied;
static volatile U plain, readers, writers, wrong, items, taken, late, longest;
static H mutex, semaphore, ping, pong, stop, pair[3];
static volatile U rounds;

static U now(void) { // microseconds
    int64_t t, f;
    QueryPerformanceCounter(&t);
    QueryPerformanceFrequency(&f);
    return (U)(uint64_t)((double)t * 1e6 / (double)f);
}
static void say(const char *name, U value) {
    char text[80];
    U n = 0, digits = 0;
    char number[12];
    while (*name) text[n++] = *name++;
    text[n++] = ' ';
    do number[digits++] = (char)('0' + value % 10); while (value /= 10);
    while (digits) text[n++] = number[--digits];
    text[n++] = '\n';
    WriteFile(GetStdHandle((U)-11), text, n, &n, 0);
}
static void run(U failure, U(CALL *body)(void *)) {
    H threads[THREADS];
    for (U i = 0; i < THREADS; ++i) CHECK(failure, threads[i] = CreateThread(0, 0, body, (void *)(uintptr_t)i, 0, 0));
    CHECK(failure, WaitForMultipleObjects(THREADS, threads, 1, FOREVER * 3) == 0);
    for (U i = 0; i < THREADS; ++i) CloseHandle(threads[i]);
}

static U CALL use_section(void *p) {
    for (U i = 0; i < 20000; ++i) {
        if (i % 7 == 0 && TryEnterCriticalSection(section)) {
            // Entered twice: the first leave must not free it.
            EnterCriticalSection(section);
            ++plain;
            LeaveCriticalSection(section);
        } else {
            if (i % 7 == 0) { --i; Sleep(0); continue; }
            EnterCriticalSection(section);
            ++plain;
        }
        if (i % 4096 == (uintptr_t)p) Sleep(1); // the others have to sleep
        LeaveCriticalSection(section);
    }
    return 0;
}
static U CALL use_srw(void *p) {
    for (U i = 0; i < 20000; ++i) {
        if ((i + (uintptr_t)p) % 4) {
            AcquireSRWLockShared(&srw);
            __atomic_add_fetch(&readers, 1, __ATOMIC_SEQ_CST);
            if (writers) wrong = 1;
            if (i % 5000 == 1) Sleep(1);
            __atomic_sub_fetch(&readers, 1, __ATOMIC_SEQ_CST);
            ReleaseSRWLockShared(&srw);
        } else {
            AcquireSRWLockExclusive(&srw);
            if (__atomic_add_fetch(&writers, 1, __ATOMIC_SEQ_CST) != 1 || readers) wrong = 1;
            ++plain;
            if (i % 5000 == 2) Sleep(1);
            __atomic_sub_fetch(&writers, 1, __ATOMIC_SEQ_CST);
            ReleaseSRWLockExclusive(&srw);
        }
    }
    return 0;
}
static U CALL use_mutex(void *p) {
    (void)p;
    for (U i = 0; i < 2000; ++i) {
        if (WaitForSingleObject(mutex, FOREVER) || WaitForSingleObject(mutex, FOREVER)) wrong = 1;
        ++plain;
        if (!ReleaseMutex(mutex) || !ReleaseMutex(mutex)) wrong = 1;
    }
    return 0;
}
// Half of the threads fill, half of them empty a store with room for four.
static U CALL store_section(void *p) {
    for (U i = 0; i < 4000; ++i) {
        EnterCriticalSection(section);
        if ((uintptr_t)p % 2) {
            while (items == 4) if (!SleepConditionVariableCS(&emptied, section, FOREVER)) wrong = 1;
            ++items;
            WakeConditionVariable(&filled);
        } else {
            while (!items) if (!SleepConditionVariableCS(&filled, section, FOREVER)) wrong = 1;
            --items;
            ++taken;
            WakeConditionVariable(&emptied);
        }
        LeaveCriticalSection(section);
    }
    return 0;
}
static U CALL store_srw(void *p) {
    for (U i = 0; i < 4000; ++i) {
        AcquireSRWLockExclusive(&srw);
        if ((uintptr_t)p % 2) {
            while (items == 4) if (!SleepConditionVariableSRW(&emptied, &srw, FOREVER, 0)) wrong = 1;
            ++items;
            WakeAllConditionVariable(&filled);
        } else {
            while (!items) if (!SleepConditionVariableSRW(&filled, &srw, FOREVER, 0)) wrong = 1;
            --items;
            ++taken;
            WakeAllConditionVariable(&emptied);
        }
        ReleaseSRWLockExclusive(&srw);
    }
    return 0;
}
static U CALL use_semaphore(void *p) {
    for (U i = 0; i < 3000; ++i) {
        if ((uintptr_t)p % 2) {
            if (!ReleaseSemaphore(semaphore, 1, 0)) wrong = 1;
        } else {
            if (WaitForSingleObject(semaphore, FOREVER)) wrong = 1;
            __atomic_add_fetch(&taken, 1, __ATOMIC_SEQ_CST);
        }
    }
    return 0;
}
static U CALL echo(void *p) {
    H both[2] = {stop, ping};
    (void)p;
    for (;;) {
        U which = WaitForMultipleObjects(2, both, 0, FOREVER);
        if (which == 0) return 5;
        if (which != 1 || !SetEvent(pong)) return 6;
    }
}
static void waited(U us, U limit) {
    if (us > longest) longest = us;
    if (us > limit) ++late;
}
static U CALL set_later(void *p) {
    Sleep(20);
    SetEvent((H)p);
    return 0;
}
static U CALL keep_mutex(void *p) {
    (void)p;
    return WaitForSingleObject(mutex, 0);
}
static U CALL nothing(void *p) { return (U)(uintptr_t)p; }

void __stdcall start(void) {
    U begin = now(), id;
    InitializeCriticalSection(section);
    run(1, use_section);
    CHECK(2, plain == THREADS * 20000);
    say("critical section us", now() - begin);
    begin = now(), plain = 0;
    run(3, use_srw);
    CHECK(4, !wrong && plain == THREADS * 5000 && !srw);
    say("srw lock us", now() - begin);
    begin = now(), plain = 0;
    CHECK(5, mutex = CreateMutexA(0, 0, 0));
    run(6, use_mutex);
    CHECK(7, !wrong && plain == THREADS * 2000);
    say("mutex us", now() - begin);
    begin = now();
    run(8, store_section);
    CHECK(9, !wrong && !items && taken == THREADS / 2 * 4000);
    say("condition variable with section us", now() - begin);
    begin = now(), taken = 0;
    run(10, store_srw);
    CHECK(11, !wrong && !items && taken == THREADS / 2 * 4000 && !srw);
    say("condition variable with srw lock us", now() - begin);
    begin = now(), taken = 0;
    CHECK(12, semaphore = CreateSemaphoreA(0, 0, 100000, 0));
    run(13, use_semaphore);
    CHECK(14, !wrong && taken == THREADS / 2 * 3000 && WaitForSingleObject(semaphore, 0) == TIMEOUT);
    say("semaphore us", now() - begin);

    // Events to a thread that waits for one of two, and back.
    ping = CreateEventA(0, 0, 0, 0), pong = CreateEventA(0, 0, 0, 0), stop = CreateEventA(0, 1, 0, 0);
    H thread = CreateThread(0, 0, echo, 0, 0, &id);
    CHECK(20, ping && pong && stop && thread);
    U all = now();
    for (rounds = 0; rounds < 3000; ++rounds) {
        begin = now();
        CHECK(21, SetEvent(ping) && WaitForSingleObject(pong, FOREVER) == 0);
        waited(now() - begin, 60000);
    }
    say("3000 events and back us", now() - all);
    CHECK(22, SetEvent(stop) && WaitForSingleObject(thread, FOREVER) == 0);
    CloseHandle(thread);
    // Ends of threads.
    all = now();
    for (U i = 0; i < 200; ++i) {
        CHECK(23, thread = CreateThread(0, 0, nothing, 0, 0, &id));
        begin = now();
        H either[2] = {stop, thread};
        CHECK(24, ResetEvent(stop) && WaitForMultipleObjects(2, either, 0, FOREVER) == 1);
        waited(now() - begin, 60000);
        CloseHandle(thread);
    }
    say("200 threads us", now() - all);

    // Order, limits and the wait for all.
    for (U i = 0; i < 3; ++i) CHECK(30, pair[i] = CreateEventA(0, 0, 0, 0));
    CHECK(31, WaitForMultipleObjects(3, pair, 0, 0) == TIMEOUT && WaitForMultipleObjects(3, pair, 1, 0) == TIMEOUT);
    CHECK(32, SetEvent(pair[2]) && SetEvent(pair[1]) && WaitForMultipleObjects(3, pair, 0, 1000) == 1);
    CHECK(33, WaitForMultipleObjects(3, pair, 1, 30) == TIMEOUT && WaitForSingleObject(pair[2], 0) == 0);
    begin = now();
    CHECK(34, WaitForMultipleObjects(3, pair, 0, 50) == TIMEOUT && now() - begin >= 45000);
    begin = now();
    CHECK(35, WaitForSingleObject(pair[0], 50) == TIMEOUT && now() - begin >= 45000);
    CHECK(36, SetEvent(pair[0]) && SetEvent(pair[1]));
    begin = now();
    CHECK(37, thread = CreateThread(0, 0, set_later, (void *)pair[2], 0, &id));
    CHECK(38, WaitForMultipleObjects(3, pair, 1, FOREVER) == 0);
    waited(now() - begin, 80000);
    CHECK(39, WaitForMultipleObjects(3, pair, 0, 0) == TIMEOUT);
    CHECK(40, WaitForSingleObject(thread, FOREVER) == 0);
    H twice[2] = {pair[0], pair[0]}, bad[2] = {pair[0], 0x52345670};
    CHECK(41, WaitForMultipleObjects(2, twice, 1, 0) == ~0u && WaitForMultipleObjects(2, bad, 0, 0) == ~0u);
    // A thread that ends with the mutex leaves it behind.
    CHECK(42, thread = CreateThread(0, 0, keep_mutex, 0, 0, &id));
    CHECK(43, WaitForSingleObject(thread, FOREVER) == 0);
    H objects[2] = {pair[0], mutex};
    CHECK(44, WaitForMultipleObjects(2, objects, 0, FOREVER) == 0x81 && ReleaseMutex(mutex));
    DeleteCriticalSection(section);
    say("longest wait us", longest);
    say("late", late);
    ExitProcess(late ? 50 : 0);
}
