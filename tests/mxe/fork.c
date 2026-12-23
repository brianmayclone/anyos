#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <unistd.h>
#include <signal.h>
/* A child must not inherit locks of threads that it does not have. Here they
 * run new code all the time, which the translator for ARM64 has to translate. */
#define F(n) __attribute__((noinline)) static double f##n(double x) { for (int i = 0; i < 3; i++) x = x * n + i; return x; }
#define T(n) F(n##0) F(n##1) F(n##2) F(n##3) F(n##4) F(n##5) F(n##6) F(n##7) F(n##8) F(n##9)
T(1) T(2) T(3) T(4) T(5) T(6) T(7) T(8) T(9)
#define G(n) x = f##n(x);
#define U(n) G(n##0) G(n##1) G(n##2) G(n##3) G(n##4) G(n##5) G(n##6) G(n##7) G(n##8) G(n##9)
static double all(double x) { U(1) U(2) U(3) U(4) U(5) U(6) U(7) U(8) U(9) return x; }
static void *once(void *p) { volatile double d = all(1); (void)d; return p; }
static void *work(void *p) { for (int i = 0; i < 60; i++) { pthread_t t; pthread_create(&t, 0, once, 0); pthread_join(t, 0); } return p; }
int main(void) { pthread_t t[6]; for (int i = 0; i < 6; i++) pthread_create(t + i, 0, work, 0); int good = 0;
  for (int i = 0; i < 100; i++) { pid_t c = fork(); if (!c) { alarm(5); volatile double d = all(2); (void)d; _exit(7); } int s; waitpid(c, &s, 0); good += WIFEXITED(s) && WEXITSTATUS(s) == 7; }
  for (int i = 0; i < 6; i++) pthread_join(t[i], 0); printf("fork: %d checks, %d failures\n", 100, 100 - good); return good != 100; }
