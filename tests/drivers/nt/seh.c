// SPDX-License-Identifier: MIT
// Exceptions as a Windows driver handles them, for the test on the host and in a guest.
typedef unsigned u32; typedef unsigned long long u64;
#define IMP __declspec(dllimport)
IMP __declspec(noreturn) void ExRaiseStatus(u32);
IMP void ProbeForRead(const void *, u64, u32);
IMP u64 RtlCompareMemory(const void *, const void *, u64);
IMP u64 strlen(const void *), wcslen(const void *), strnlen(const void *, u64);
IMP int strcmp(const void *, const void *), strncmp(const void *, const void *, u64);
IMP int strncpy_s(char *, u64, const void *, u64), strcpy_s(char *, u64, const void *);
IMP int strcat_s(char *, u64, const void *), memcpy_s(void *, u64, const void *, u64);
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

// Each function for text with good addresses. 0 or the number of the first wrong answer.
__declspec(noinline) static u64 texts(void) {
	static char many[3 * 4096], out[8];
	static const unsigned short wide[] = {'w', 'i', 'd', 'e', 0};
	for (int i = 0; i < 9000; i++) many[i] = 'a';
	u64 n = 0;
#define IS(what) do { n++; if (!(what)) return n; } while (0)
	IS(strlen("four") == 4 && strlen("") == 0);
	IS(strlen(many) == 9000 && strlen(many + 4095) == 4905);
	IS(wcslen(wide) == 4 && strnlen(many, 5000) == 5000 && strnlen("ab", 9) == 2 && strnlen((void *)16, 0) == 0);
	// Items that lie across the end of a page
	many[8999] = 0;
	IS(wcslen(many + 1) == 4499);
	IS(!strcmp("same", "same") && strcmp("a", "b") < 0 && strcmp("ab", "a") > 0);
	IS(!strncmp("abc", "abd", 2) && strncmp("abc", "abd", 3) < 0 && !strncmp((void *)16, (void *)16, 0));
	IS(!strncpy_s(out, 8, "abcdef", 3) && !strcmp(out, "abc"));
	IS(!strcat_s(out, 8, "defg") && !strcmp(out, "abcdefg"));
	IS(strncpy_s(out, 4, "abcdef", 5) == 34 && !out[0]);
	IS(!strcpy_s(out, 8, "1234567") && strlen(out) == 7);
	IS(!memcpy_s(out, 8, "xy", 2) && out[0] == 'x' && out[2] == '3' && memcpy_s(out, 1, "xy", 2) == 34);
	IS(RtlCompareMemory("abcd", "abxd", 4) == 2 && RtlCompareMemory(many, many, 9000) == 9000);
	return 0;
}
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
		case 9: r = texts(); break;
		case 10: r = strlen((void *)wrong); break;
		case 11: r = wcslen((void *)wrong); break;
		case 12: r = strnlen((void *)wrong, 9); break;
		case 13: r = strcmp("text", (void *)wrong); break;
		case 14: r = strncmp((void *)wrong, "text", 4); break;
		case 15: { char out[8]; r = strncpy_s(out, 8, (void *)wrong, 3); } break;
		case 16: r = strcpy_s((void *)wrong, 8, "text"); break;
		case 17: { char out[8] = "a"; r = strcat_s(out, 8, (void *)wrong); } break;
		case 18: { char out[8]; r = memcpy_s(out, 8, (void *)wrong, 8); } break;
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
