// SPDX-License-Identifier: MIT
// Cross-check CRT decomposition at both ends of each IEEE binary format.
int _fltused;
__declspec(dllimport) double frexp(double, int *);
__declspec(dllimport) float frexpf(float, int *);
__declspec(dllimport) __declspec(noreturn) void ExitProcess(unsigned);
typedef union { double x; unsigned long long bits; } Real;
typedef union { float x; unsigned bits; } Single;

void mainCRTStartup(void) {
    static const struct { double value, fraction; int exponent; } cases[] = {
        {0., 0., 0}, {-0., -0., 0}, {1., 0.5, 1}, {-6., -0.75, 3},
        {0x1p-1074, 0.5, -1073}, {-0x1p-1022, -0.5, -1021},
        {0x1.fffffffffffffp1023, 0x1.fffffffffffffp-1, 1024},
        {__builtin_inf(), __builtin_inf(), 0}
    };
    for (unsigned i = 0; i < sizeof(cases) / sizeof(*cases); i++) {
        int n = 777;
        Real f = {.x = frexp(cases[i].value, &n)};
        if (f.bits != (Real){.x = cases[i].fraction}.bits || n != cases[i].exponent)
            ExitProcess(10 + i);
    }
    int n = 777;
    if (!__builtin_isnan(frexp(__builtin_nan(""), &n))) ExitProcess(20);
    if (frexpf(0x1p-149f, &n) != 0.5f || n != -148) ExitProcess(21);
    if (frexpf(-0x1.fffffep127f, &n) != -0x1.fffffep-1f || n != 128) ExitProcess(22);
    if ((Single){.x = frexpf(-0.f, &n)}.bits != 0x80000000u || n) ExitProcess(23);
    ExitProcess(0);
}
