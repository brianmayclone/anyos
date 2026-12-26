// Old and rare functions of libSystem.
#include <math.h>
#include <stdlib.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdint.h>
#include <string.h>
#include <sys/time.h>
#include <wchar.h>
#include <wctype.h>
#include <mach/mach.h>
#include <stdio.h>

long double cbrtl(long double x) { long double y = cbrt((double)x); if (y == 0 || !isfinite(y)) return y; return y - (y - x / (y * y)) / 3; }
#define POWER(T, name) T name(T x, int n) { unsigned m = n < 0 ? 0u - (unsigned)n : (unsigned)n; T r = 1; for (;; x *= x) { if (m & 1) r *= x; if (!(m >>= 1)) break; } return n < 0 ? 1 / r : r; }
float erfcf(float x) { return (float)erfc(x); }
float nexttowardf(float x, long double y) {
  if (isnan(x) || isnan(y)) return x + (float)y; if (x == y) return (float)y;
  union { float f; uint32_t i; } u = {x}; if (x == 0) { u.i = 1; return copysignf(u.f, (float)y); }
  if ((x < y) == (x > 0)) u.i++; else u.i--; return u.f;
}
char *fgetln(FILE *f, size_t *n) { static _Thread_local char *line; static _Thread_local size_t room; const ssize_t got = getline(&line, &room, f); *n = got > 0 ? (size_t)got : 0; return got > 0 ? line : NULL; }
POWER(double, __powidf2) POWER(float, __powisf2)
double __floattidf(__int128 v) { return ldexp((double)(int64_t)(v >> 64), 64) + (double)(uint64_t)v; }
struct old_time { time_t time; unsigned short millitm; short timezone, dstflag; };
int ftime(struct old_time *t) { struct timeval v; gettimeofday(&v, NULL); *t = (struct old_time){v.tv_sec, (unsigned short)(v.tv_usec / 1000), 0, 0}; return 0; }
int wcsncasecmp(const wchar_t *a, const wchar_t *b, size_t n) { for (; n; n--, a++, b++) { wint_t x = towlower((wint_t)*a), y = towlower((wint_t)*b); if (x != y) return x < y ? -1 : 1; if (!x) break; } return 0; }
void pthread_yield_np(void) { sched_yield(); }
void mach_error(const char *what, kern_return_t e) { fprintf(stderr, "%s (0x%x)\n", what, (unsigned)e); }
// Marks for the tools of developers. Nobody records them.
int kdebug_signpost(uint32_t c, uintptr_t a, uintptr_t b, uintptr_t d, uintptr_t e) { return 0; }
int kdebug_signpost_start(uint32_t c, uintptr_t a, uintptr_t b, uintptr_t d, uintptr_t e) { return 0; }
int kdebug_signpost_end(uint32_t c, uintptr_t a, uintptr_t b, uintptr_t d, uintptr_t e) { return 0; }
const char *const sys_siglist[32] = {"Signal 0", "Hangup", "Interrupt", "Quit", "Illegal instruction", "Trace/BPT trap", "Abort trap", "EMT trap", "Floating point exception", "Killed", "Bus error", "Segmentation fault", "Bad system call", "Broken pipe", "Alarm clock", "Terminated",
  "Urgent I/O condition", "Suspended (signal)", "Suspended", "Continued", "Child exited", "Stopped (tty input)", "Stopped (tty output)", "I/O possible", "Cputime limit exceeded", "Filesize limit exceeded", "Virtual timer expired", "Profiling timer expired", "Window size changes", "Information request", "User defined signal 1", "User defined signal 2"};
wchar_t *fgetws(wchar_t *s, int n, FILE *f) { int i = 0; while (i < n - 1) { wint_t c = fgetwc(f); if (c == WEOF) break; s[i++] = (wchar_t)c; if (c == L'\n') break; } if (n < 1 || !i) return NULL; s[i] = 0; return s; }
extern void abort(void); void _os_crash(const char *why) { fprintf(stderr, "%s\n", why ? why : ""); abort(); }
