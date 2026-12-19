// Exercise Bionic itself, with no host CRT or host libc.
#include <stddef.h>
extern void *malloc(size_t);
extern void free(void *);
extern int snprintf(char *, size_t, const char *, ...);
extern long write(int, const void *, size_t);
extern void _exit(int) __attribute__((noreturn));
extern int getpid(void);
extern size_t strlen(const char *);

__attribute__((force_align_arg_pointer)) void _start(void) {
  char *out = malloc(128);
  if (!out)
    _exit(10);
  int n = snprintf(out, 128, "AXE_BIONIC_OK pid=%d\n", getpid());
  if (n < 1 || n >= 128 || strlen(out) != (size_t)n)
    _exit(11);
  if (write(1, out, (size_t)n) != n)
    _exit(12);
  free(out);
  _exit(0);
}
