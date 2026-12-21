// SPDX-License-Identifier: MIT
// Cross-check CRT decomposition at both ends of each IEEE binary format.
int _fltused;
__declspec(dllimport) double copysign(double, double);
__declspec(dllimport) float copysignf(float, float);
__declspec(dllimport) double modf(double, double *);
__declspec(dllimport) float modff(float, float *);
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
    double whole;
    float single;
    if (copysign(-3., 0.) != 3. || copysignf(2.f, -0.f) != -2.f) ExitProcess(24);
    if (modf(-6.75, &whole) != -0.75 || whole != -6.) ExitProcess(25);
    if (modff(0.125f, &single) != 0.125f || single != 0.f) ExitProcess(26);
    if ((Real){.x = modf(-4., &whole)}.bits != 0x8000000000000000ull || whole != -4.) ExitProcess(27);
    if (modf(__builtin_inf(), &whole) != 0. || whole != __builtin_inf()) ExitProcess(28);
    if (!__builtin_isnan(modf(__builtin_nan(""), &whole)) || !__builtin_isnan(whole)) ExitProcess(29);
    if (modf(-0x1p-1074, &whole) != -0x1p-1074 || (Real){.x = whole}.bits != 0x8000000000000000ull)
        ExitProcess(30);
    ExitProcess(0);
}
