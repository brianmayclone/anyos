// SPDX-License-Identifier: MIT
// Bits 0 to 5 mark unchanged errno after no match, one match and two matches.
typedef long long Handle;
typedef unsigned short W;
#define I __declspec(dllimport)
I Handle _wfindfirst64(const W *, void *);
I int _wfindnext64(Handle, void *);
I int _findclose(Handle);
I int *_errno(void);
I void ExitProcess(unsigned);
static unsigned long long record[96];

static unsigned check(const W *pattern, unsigned count, int seed) {
    int *e = _errno();
    if (!e) ExitProcess(64);
    *e = seed;
    Handle h = _wfindfirst64(pattern, record);
    int err = *e;
    if (!count) {
        if (h != -1) ExitProcess(65);
    } else {
        if (h == -1) ExitProcess(66);
        for (unsigned n = 1; n < count; ++n)
            if (_wfindnext64(h, record) != 0) ExitProcess(67);
        *e = seed;
        if (_wfindnext64(h, record) != -1) ExitProcess(68);
        err = *e;
        if (_findclose(h)) ExitProcess(69);
    }
    if (err != 2 && err != seed) ExitProcess(70);
    return err != 2;
}

void mainCRTStartup(void) {
    unsigned failures = 0;
    for (unsigned i = 0; i < 2; ++i) {
        const int seed = i ? 77 : 0;
        failures |= check(L"C:\\iter2562\\missing.*", 0, seed) << (2*i);
        failures |= check(L"C:\\iter2562\\item.txt", 1, seed) << (2*i + 1);
        failures |= check(L"C:\\iter2562\\item*.txt", 2, seed) << (4 + i);
    }
    ExitProcess(failures);
}
