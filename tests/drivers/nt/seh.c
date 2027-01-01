// SPDX-License-Identifier: MIT
// Exceptions as a Windows driver handles them, for the test on the host and in a guest.
typedef unsigned u32; typedef unsigned long long u64;
#define IMP __declspec(dllimport)
IMP __declspec(noreturn) void ExRaiseStatus(u32);
IMP void ProbeForRead(const void *, u64, u32);
IMP u64 RtlCompareMemory(const void *, const void *, u64);
int _fltused;
#define CODE __exception_code()
static volatile int steps;
__declspec(noinline) static int deep(volatile int *p, int n) {
	volatile int keep[40]; keep[n] = n;
	return n ? deep(p, n - 1) + keep[n] : *p;
}
__declspec(noinline) static int cleans(volatile int *p) {
	int v = 0;
	__try { v = deep(p, 5); } __finally { steps = steps * 10 + 1 + __abnormal_termination(); }
	return v;
}
__declspec(noinline) static int filter(u32 code, u32 wanted) { steps = steps * 10 + 3; return code == wanted; }
__declspec(noinline) static double sum(double a, double b) { return a * 3 + b; }

__declspec(dllexport) u64 run(int what, volatile int *wrong, volatile int *right) {
	steps = 0;
	double a = *right, b = a + 1, c = sum(a, b), d = sum(b, c), e = sum(c, d);
	u64 r = 0;
	__try {
		switch (what) {
		case 0: r = *right; break;
		case 1: r = *wrong; break;                       // in the function itself
		case 2: r = cleans(wrong); break;                // below another one that cleans up
		case 3:                                          // the inner one does not want it
			__try { r = cleans(wrong); } __except (filter(CODE, 0x1234)) { r = 77; }
			break;
		case 4: __try { ExRaiseStatus(0xc0000123); } __except (filter(CODE, 0xc0000123)) { r = 88; } break;
		case 5: ProbeForRead((void *)0x900000000000, 8, 1); break;
		case 6: r = RtlCompareMemory((void *)wrong, (void *)right, 4); break;
		case 7: r = cleans(right); break;
		case 8: { volatile int zero = 0; r = *right / zero; } break;
		}
	} __except (1) { r = CODE; }
	// What the compiler keeps in registers has to be the same as before.
	if (c != a * 3 + b || d != b * 3 + c || e != c * 3 + d) return ~0ull;
	return r | (u64)steps << 32;
}
// Nobody handles it.
__declspec(dllexport) u64 alone(volatile int *wrong) { return cleans(wrong); }
u32 DriverEntry(void *a, void *b) { return 0; }
