// SPDX-License-Identifier: MIT
// An escaping exception must not reach a catch outside noexcept.
extern "C" __declspec(dllimport) __declspec(noreturn) void ExitProcess(unsigned);
extern "C" __declspec(dllimport) void (*set_terminate(void (*)()))();
static void expected() { ExitProcess(42); }
__declspec(noinline) static void fail() { throw 7; }
__declspec(noinline) static void boundary() noexcept { fail(); }
extern "C" void mainCRTStartup() {
    set_terminate(expected);
    try { boundary(); }
    catch (...) { ExitProcess(98); }
    ExitProcess(99);
}
