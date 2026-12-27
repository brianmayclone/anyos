// SPDX-License-Identifier: MIT
// Minimal typed throw across a real ARM64 call frame, no standard library.
extern "C" __declspec(dllimport) __declspec(noreturn) void ExitProcess(unsigned);

__declspec(noinline) static void raise_int(int n) { throw n; }

extern "C" void mainCRTStartup() {
    try {
        raise_int(42);
    } catch (int value) {
        ExitProcess(value == 42 ? 42 : 51);
    }
    ExitProcess(52);
}
