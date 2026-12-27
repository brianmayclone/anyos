// SPDX-License-Identifier: MIT
// C++ exceptions the way Microsoft's compiler lays them out: catch by value
// and by reference, throwing again from nested blocks, a new exception out of
// a catch block, and objects that end on the way.
// Exit code 0, or the number of the line that failed. The argument 1 to 9 runs
// only that case.
extern "C" __declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
extern "C" __declspec(dllimport) const char *__stdcall GetCommandLineA();
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static int alive, ended, copies;
struct Guard {
    int id;
    explicit Guard(int n) : id(n) { ++alive; }
    ~Guard() { --alive; ended = ended * 10 + id; }
};
struct Base {
    int code;
    explicit Base(int c) : code(c) {}
};
struct Error : Base {
    int more;
    Error(int c, int m) : Base(c), more(m) { ++alive; }
    Error(const Error &o) : Base(o.code), more(o.more) { ++alive, ++copies; }
    ~Error() { --alive; }
};
struct Other { int pad[3]; };
struct Second : Other, Base {
    explicit Second(int c) : Base(c) {}
};

__declspec(noinline) static void raise(int kind) {
    Guard g(1);
    if (kind == 1) throw 42;
    if (kind == 2) throw "text";
    if (kind == 3) throw Error(7, 8);
    if (kind == 4) throw Second(9);
}
__declspec(noinline) static void again() { throw; }

static void simple() {
    int got = 0;
    try { raise(1); } catch (int n) { got = n; }
    CHECK(got == 42 && !alive);
    try { raise(2); } catch (int) { got = 1; } catch (const char *s) { got = s[0]; }
    CHECK(got == 't' && !alive);
    try { raise(3); } catch (...) { got = 5; }
    CHECK(got == 5 && !alive);
    try { raise(0); } catch (...) { got = 6; }
    CHECK(got == 5);
}
static void values() {
    int got = 0;
    copies = 0;
    try { raise(3); } catch (Error e) { got = e.code * 10 + e.more; e.code = 0; }
    CHECK(got == 78 && !alive && copies >= 1);
    try { raise(3); } catch (Base b) { got = b.code; }
    CHECK(got == 7 && !alive);
    try { raise(3); } catch (const Error &e) { got = e.more; }
    CHECK(got == 8 && !alive);
    try { raise(4); } catch (const Base &b) { got = b.code; }
    CHECK(got == 9 && !alive);
    try { raise(4); } catch (Base b) { got = b.code + 1; }
    CHECK(got == 10 && !alive);
}
// Throwing again inside of a function with several blocks.
static void nested() {
    int got = 0;
    ended = 0;
    try {
        Guard outer(2);
        try {
            Guard inner(3);
            raise(1);
        } catch (int) {
            Guard here(4);
            got = 1;
            throw;
        }
        got = 100;
    } catch (int n) {
        got += n;
    }
    CHECK(got == 43 && !alive && ended == 1342);
}
__declspec(noinline) static void passes(int kind, bool helper) {
    Guard whole(5);
    try {
        Guard part(6);
        try { raise(kind); } catch (Other &) { CHECK(0); }
    } catch (...) {
        Guard here(7);
        if (helper) again();
        throw;
    }
}
static void functions() {
    int got = 0;
    for (int helper = 0; helper < 2; ++helper) {
        ended = 0;
        try { passes(3, helper); } catch (Error &e) { got = e.code; CHECK(alive == 1); }
        CHECK(got == 7 && !alive && ended == 1675);
        ended = 0;
        try { passes(1, helper); } catch (long) { got = 0; } catch (int n) { got = n; }
        CHECK(got == 42 && !alive && ended == 1675);
    }
}
// A new exception out of a catch block ends the first one.
__declspec(noinline) static void replaces(int kind) {
    Guard whole(5);
    try { raise(kind); } catch (Error &e) {
        Guard here(6);
        throw e.code + 100;
    }
}
static void replaced() {
    int got = 0;
    ended = 0;
    try { replaces(3); } catch (int n) { got = n; }
    CHECK(got == 107 && !alive && ended == 165);
    try {
        try { raise(1); } catch (int n) { throw Error(n, 1); }
    } catch (Error &e) { got = e.code; }
    CHECK(got == 42 && !alive);
}
static void inside() {
    int got = 0;
    try { raise(3); } catch (Error &e) {
        try { raise(1); } catch (int n) { got = n; }
        got += e.code;
        try { passes(2, true); } catch (const char *) { got += 100; }
        CHECK(e.more == 8);
    }
    CHECK(got == 149 && !alive);
}
static void again_after_inner() {
    int got = 0;
    try {
        try { raise(3); } catch (Error &) {
            try { raise(1); } catch (int) { got = 1; }
            throw; // the first one
        }
    } catch (Error &e) { got += e.code; } catch (int) { got = 1000; }
    CHECK(got == 8 && !alive);
}
static int leaves(int kind) {
    for (int i = 0; i < 3; ++i) {
        Guard g(8);
        try { raise(kind); } catch (int n) {
            if (i == 1) return n;
            continue;
        } catch (...) { break; }
    }
    return -1;
}
static void jumps() {
    CHECK(leaves(1) == 42 && !alive);
    CHECK(leaves(3) == -1 && !alive);
}
static void many() {
    int got = 0;
    for (int i = 0; i < 2000; ++i)
        try { passes(1 + i % 3, i & 1); } catch (int) { ++got; } catch (const char *) { ++got; } catch (Error) { ++got; }
    CHECK(got == 2000 && !alive);
}

extern "C" void mainCRTStartup() {
    static void (*const cases[])() = {simple, values, nested, functions, replaced, inside, again_after_inner, jumps, many};
    const char *line = GetCommandLineA();
    while (*line) ++line;
    while (line[-1] == ' ') --line;
    const int one = line[-1] - '1';
    for (int i = 0; i < 9; ++i)
        if (one == i || one < 0 || one > 8) cases[i]();
    ExitProcess(0);
}
