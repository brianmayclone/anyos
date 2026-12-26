/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <stddef.h>
#include <sys/types.h>
#define EXIT_FAILURE 1
#define EXIT_SUCCESS 0
#define RAND_MAX 0x7fffffff
#define MB_CUR_MAX (___mb_cur_max())
typedef struct { int quot, rem; } div_t; typedef struct { long quot, rem; } ldiv_t; typedef struct { long long quot, rem; } lldiv_t;
__BEGIN_DECLS

int ___mb_cur_max(void);
void *malloc(size_t); void *calloc(size_t, size_t); void *realloc(void *, size_t); void *reallocf(void *, size_t); void free(void *); void *valloc(size_t);
void *aligned_alloc(size_t, size_t); int posix_memalign(void **, size_t, size_t);
void abort(void) __dead2; void exit(int) __dead2; void _Exit(int) __dead2; void quick_exit(int) __dead2;
int atexit(void (*)(void)); int at_quick_exit(void (*)(void));
int abs(int) __pure2; long labs(long) __pure2; long long llabs(long long) __pure2;
div_t div(int, int) __pure2; ldiv_t ldiv(long, long) __pure2; lldiv_t lldiv(long long, long long) __pure2;
double atof(const char *); int atoi(const char *); long atol(const char *); long long atoll(const char *);
double strtod(const char *, char **); float strtof(const char *, char **); long double strtold(const char *, char **);
long strtol(const char *, char **, int); unsigned long strtoul(const char *, char **, int);
long long strtoll(const char *, char **, int); unsigned long long strtoull(const char *, char **, int);
void *bsearch(const void *, const void *, size_t, size_t, int (*)(const void *, const void *));
void qsort(void *, size_t, size_t, int (*)(const void *, const void *));
int heapsort(void *, size_t, size_t, int (*)(const void *, const void *));
int mergesort(void *, size_t, size_t, int (*)(const void *, const void *));
void qsort_r(void *, size_t, size_t, void *, int (*)(void *, const void *, const void *));
int rand(void); void srand(unsigned); int rand_r(unsigned *); long random(void); void srandom(unsigned);
double drand48(void); long lrand48(void); void srand48(long);
int mblen(const char *, size_t); int mbtowc(wchar_t *, const char *, size_t); int wctomb(char *, wchar_t);
size_t mbstowcs(wchar_t *, const char *, size_t); size_t wcstombs(char *, const wchar_t *, size_t);
char *getenv(const char *); int setenv(const char *, const char *, int); int unsetenv(const char *); int putenv(char *); int system(const char *);
char *realpath(const char *, char *) __DARWIN_EXTSN(realpath); char *mktemp(char *); int mkstemp(char *); char *mkdtemp(char *); int mkstemps(char *, int);
__uint32_t arc4random(void); __uint32_t arc4random_uniform(__uint32_t); void arc4random_buf(void *, size_t);
const char *getprogname(void); void setprogname(const char *);
__END_DECLS
