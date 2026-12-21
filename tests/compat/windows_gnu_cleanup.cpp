// SPDX-License-Identifier: MIT
// Build with x86_64-w64-mingw32-g++ -O2 -static. A typed catch without
// a cleanup does not exercise GCC's second, colliding SEH exception.
static volatile unsigned trace;
static volatile unsigned nested;
struct InnerGuard {
    ~InnerGuard() { ++nested; }
};
__attribute__((noinline)) static void another_throw() {
    InnerGuard g;
    throw 99;
}
struct Guard {
    unsigned id;
    ~Guard() {
        trace = trace * 10 + id;
        // A temporary exception inside a destructor must leave the outer
        // exception and its remaining cleanup frames intact.
        if (id == 1) {
            try { another_throw(); }
            catch (int n) { if (n != 99) nested = 100; }
        }
    }
};
__attribute__((noinline)) static void inner(int value) {
    Guard guard{1};
    if (value) throw value;
}
__attribute__((noinline)) static void outer(int value) {
    Guard guard{2};
    inner(value);
}
int main() {
    for (int i = 1; i <= 3; ++i) {
        trace = 0;
        try {
            outer(i);
            return 1;
        } catch (int value) {
            if (value != i || trace != 12 || nested != (unsigned)i) return 2;
        }
    }
    return 0;
}
