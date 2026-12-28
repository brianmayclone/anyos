// SPDX-License-Identifier: MIT
// Native Windows ARM64 MSVC exception ABI, without a standard library.
using DWORD = unsigned;
using HANDLE = void *;
#define IMPORT extern "C" __declspec(dllimport)
IMPORT HANDLE CreateThread(void *, unsigned long long, DWORD (*)(void *), void *, DWORD, DWORD *);
IMPORT DWORD WaitForSingleObject(HANDLE, DWORD);
IMPORT int GetExitCodeThread(HANDLE, DWORD *);
IMPORT int CloseHandle(HANDLE);
IMPORT __declspec(noreturn) void ExitProcess(DWORD);

IMPORT void **__current_exception(void);
IMPORT void **__current_exception_context(void);
IMPORT int *__processing_throw(void);
IMPORT int __uncaught_exceptions(void);

__declspec(noinline) static void check_exception(bool active, int count) noexcept {
    void **record = __current_exception();
    void **context = __current_exception_context();
    int *processing = __processing_throw();
    if (!record || !context || !processing || *processing != count ||
        __uncaught_exceptions() != count) ExitProcess(110);
    if (!active) {
        if (*record || *context) ExitProcess(111);
        return;
    }
    // EXCEPTION_RECORD and ARM64 CONTEXT at the original throw site.
    auto r = static_cast<unsigned *>(*record);
    auto c = static_cast<unsigned long long *>(*context);
    if (!r || r[0] != 0xe06d7363 || r[6] != 4 || r[8] != 0x19930520)
        ExitProcess(112);
    if (!c || !c[32] || !c[33]) ExitProcess(113);
}

static unsigned log_entries[16], used;
static void record(unsigned event) {
    if (used == 16) ExitProcess(61);
    log_entries[used++] = event;
}

struct Guard {
    unsigned event;
    ~Guard() { check_exception(true, 1); record(event); }
};

// The matching base is a nonzero offset from the thrown object. Its
// nontrivial copy constructor also distinguishes a real catch-by-value.
struct Prefix { int pad; };
struct Base {
    int value;
    explicit Base(int n) : value(n) {}
    Base(const Base &rhs) : value(rhs.value + 1) { record(4); }
    ~Base() { record(value == 42 ? 6 : 8); }
};
struct Derived : Prefix, Base {
    Derived() : Prefix{123}, Base(41) {}
    ~Derived() { record(7); }
};

__declspec(noinline) static void throw_derived() {
    Guard cleanup{1};
    throw Derived{};
}

__declspec(noinline) static void rethrow_derived() {
    Guard cleanup{3};
    try {
        throw_derived();
    } catch (const Base &ref) {
        check_exception(true, 0);
        if (ref.value != 41) ExitProcess(62);
        record(2);
        throw;
    }
}

__declspec(noinline) static void check_inheritance() {
    try {
        rethrow_derived();
    } catch (int) {
        ExitProcess(63);
    } catch (Base copy) {
        check_exception(true, 0);
        if (copy.value != 42) ExitProcess(64);
        record(5);
    }
    if (used != 8) ExitProcess(65);
    // A runtime can prepare the catch copy before unwinding the outer
    // guard. Require both before the body, without fixing their order.
    bool early_copy = log_entries[2] == 4;
    for (unsigned i = 0; i < used; i++) {
        unsigned expected = early_copy && (i == 2 || i == 3) ? 6 - i : i + 1;
        if (log_entries[i] != expected) ExitProcess(66 + i);
    }
}

// Test the UCRT guard protocol even when building the compiler-generated
// local static with -fno-threadsafe-statics on guests without loader TLS.
extern "C" void _Init_thread_header(int *);
extern "C" void _Init_thread_footer(int *);
extern "C" void _Init_thread_abort(int *);

static void check_guard() {
    static int guard;
    _Init_thread_header(&guard);
    if (guard != -1) ExitProcess(84);
    _Init_thread_abort(&guard);
    if (guard) ExitProcess(85);
    _Init_thread_header(&guard);
    if (guard != -1) ExitProcess(86);
    _Init_thread_footer(&guard);
    int epoch = guard;
    if (epoch == 0 || epoch == -1) ExitProcess(87);
    _Init_thread_header(&guard);
    if (guard != epoch) ExitProcess(88);
}

static unsigned initializations;
__declspec(noinline) static int initialize() {
    ++initializations;
    return 42;
}
__declspec(noinline) static int *local_static() {
    static int value = initialize();
    return &value;
}

__declspec(noinline) static void throw_number(int n) { throw n; }
__declspec(noinline) static void check_nested() {
    // Both handlers belong to the same parent frame. The rethrow must
    // preserve the exception object and skip the active inner handler.
    used = 0;
    try {
        try {
            throw_number(41);
        } catch (int &value) {
            check_exception(true, 0);
            if (value != 41 || used) ExitProcess(89);
            record(1);
            Guard cleanup{2};
            ++value;
            throw;
        }
    } catch (int value) {
        check_exception(true, 0);
        if (value != 42) ExitProcess(90);
        record(3);
    }
    if (used != 3 || log_entries[0] != 1 || log_entries[1] != 2 || log_entries[2] != 3)
        ExitProcess(91);
}

struct Original {
    ~Original() { record(3); }
};

__declspec(noinline) static void check_replacement() {
    // Escaping with a new exception must destroy the automatic object
    // in the catch and release the old exception exactly once.
    used = 0;
    try {
        try {
            throw Original{};
        } catch (const Original &) {
            check_exception(true, 0);
            record(1);
            Guard cleanup{2};
            throw_number(42);
        }
    } catch (int value) {
        check_exception(true, 0);
        if (value != 42) ExitProcess(92);
        record(4);
    }
    if (used != 4) ExitProcess(93);
    for (unsigned i = 0; i < used; i++)
        if (log_entries[i] != i + 1) ExitProcess(94 + i);
}

static DWORD worker(void *arg) {
    check_exception(false, 0);
    if (local_static() != arg || *local_static() != 42 || initializations != 1) return 74;
    try {
        throw_number(*local_static());
    } catch (int number) {
        check_exception(true, 0);
        return number == 42 ? 42 : 75;
    }
    return 76;
}

extern "C" int check_fh4();
extern "C" void mainCRTStartup() {
    if (check_fh4() != 42) ExitProcess(50);
    check_exception(false, 0);
    check_inheritance();
    check_exception(false, 0);
    check_nested();
    check_exception(false, 0);
    check_replacement();
    check_exception(false, 0);
    check_guard();
    int *p = local_static();
    if (p != local_static() || *p != 42 || initializations != 1) ExitProcess(77);
    HANDLE thread = CreateThread(nullptr, 0, worker, p, 0, nullptr);
    if (!thread) ExitProcess(78);
    DWORD code = 0;
    if (WaitForSingleObject(thread, 10000) || !GetExitCodeThread(thread, &code) ||
        !CloseHandle(thread)) ExitProcess(79);
    if (code != 42) ExitProcess(code ? code : 80);
    try {
        throw_number(17);
    } catch (const Base &) {
        ExitProcess(81);
    } catch (...) {
        check_exception(true, 0);
        ExitProcess(initializations == 1 ? 42 : 82);
    }
    ExitProcess(83);
}
