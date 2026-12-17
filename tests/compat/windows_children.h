// SPDX-License-Identifier: MIT
// Native byte pipes with Win64 handles and DWORD byte counts.
typedef struct {
    unsigned length;
    void *descriptor;
    int inherit;
} SecurityAttributes;
IMPORT int CreatePipe(uintptr_t *, uintptr_t *, const SecurityAttributes *, unsigned);
IMPORT int SetHandleInformation(uintptr_t, unsigned, unsigned);
IMPORT int GetHandleInformation(uintptr_t, unsigned *);
IMPORT int PeekNamedPipe(uintptr_t, void *, unsigned, unsigned *, unsigned *, unsigned *);
IMPORT int ReadFile(uintptr_t, void *, unsigned, unsigned *, void *);
IMPORT int WriteFile(uintptr_t, const void *, unsigned, unsigned *, void *);

static void test_pipes(void) {
    SecurityAttributes sa = {sizeof sa, NULL, 1};
    uintptr_t r, w;
    unsigned flags, n, available, left;
    if (CreatePipe(&r, &r, NULL, 0) || GetLastError() != 87 ||
        !CreatePipe(&r, &w, &sa, 0) || r == w || r < 3 || w < 3 ||
        !GetHandleInformation(r, &flags) || flags != 1 ||
        GetHandleInformation(r | 1ull << 32, &flags) || GetLastError() != 6 ||
        !SetHandleInformation(r, 1, 0) || !GetHandleInformation(r, &flags) || flags)
        ExitProcess(221);
    unsigned word = 0;
    if (!WriteFile(w, "pipe", 4, &n, NULL) || n != 4 ||
        !PeekNamedPipe(r, &word, 2, &n, &available, &left) ||
        n != 2 || available != 4 || left || word != 0x6970 ||
        !ReadFile(r, &word, 4, &n, NULL) || n != 4 || word != 0x65706970 ||
        !CloseHandle(w) || ReadFile(r, &word, 4, &n, NULL) || n || GetLastError() != 109 ||
        PeekNamedPipe(r, NULL, 0, NULL, NULL, NULL) || GetLastError() != 109 ||
        !CloseHandle(r) || GetHandleInformation(r, &flags) || GetLastError() != 6)
        ExitProcess(222);
}
